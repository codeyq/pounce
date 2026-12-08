//! Hooks: what this Mac does around renders and with projects by itself: a notification, a sound, a script of the person, a call of a web address. They are kept on
//! this Mac; a project and a job only say their names. One that an agent or a file made does nothing before a person has reviewed it, for exactly what it is (its
//! script included); all of them are off until the person has switched them on (`doors`). One that fails or does not end never holds up a render.
use crate::doors::Door;
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const EVENTS: [&str; 6] = ["render.before", "render.after", "render.failed", "render.cancelled", "project.opened", "project.saved"];
pub const KINDS: [&str; 4] = ["notify", "sound", "script", "webhook"];
pub const MOST: usize = 64;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hook {
    pub name: String,
    pub on: Vec<String>,
    pub kind: String,
    /// Every job, whether it names the hook or not.
    pub all_jobs: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sound: String,
    pub timeout: f64,
    pub retries: u32,
    pub by: String,
    /// What a person found good (`hash`): all of it, with the text of its script.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reviewed: String,
}
impl Default for Hook {
    fn default() -> Hook {
        Hook { name: String::new(), on: vec!["render.after".into()], kind: "notify".into(), all_jobs: false, path: String::new(), args: vec![], url: String::new(), sound: String::new(), timeout: 10.0, retries: 0, by: String::new(), reviewed: String::new() }
    }
}
/// The host of an address of the web, and whether it is this Mac.
pub fn host(url: &str) -> Result<(String, bool)> {
    let (scheme, rest) = url.split_once("://").context("url begins with https:// (http:// for this Mac alone)")?;
    let at = rest.split(['/', '?', '#']).next().unwrap_or("");
    ensure!(!at.contains('@'), "a name and a password in the url are seen by everybody: leave them out");
    let h = if let Some(v6) = at.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { at.split(':').next().unwrap_or("") };
    ensure!(!h.is_empty() && url.len() < 2000 && !url.chars().any(|c| c.is_whitespace() || c.is_control()), "'{url}' is no address");
    let here = matches!(h, "localhost" | "127.0.0.1" | "::1");
    ensure!(scheme == "https" || scheme == "http" && here, "'{url}': https:// alone, but for this Mac (http://localhost)");
    // (what one program takes for the host is the host for every other one, whoever connects)
    let v6 = at.starts_with('[');
    let port = if v6 { at.split_once(']').map_or("", |x| x.1) } else { &at[h.len()..] };
    let letters = h.chars().all(|c| if v6 { c.is_ascii_hexdigit() || c == ':' } else { c.is_alphanumeric() || matches!(c, '-' | '.' | '_') });
    let port = port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.parse::<u16>().is_ok_and(|p| p > 0) && p.bytes().all(|b| b.is_ascii_digit()));
    ensure!(letters && port && !url.contains(['{', '}', '\\', '^', '`', '|', '<', '>', '"']), "'{url}' is no address");
    Ok((h.into(), here))
}
/// Where an address of the web is, without the rest of it.
pub fn place(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return String::new() };
    let at = rest.split(['/', '?', '#']).next().unwrap_or("");
    format!("{scheme}://{at}{}", if rest.len() > at.len() + 1 { "/…" } else { "" })
}
impl Hook {
    pub fn check(&self) -> Result<()> {
        // (what is read of it is what it is: no letter that hides or turns the line)
        ensure!(!self.name.trim().is_empty() && plain::name(&self.name, 60) == self.name && !self.name.contains(','), "name: up to 60 letters, no comma");
        ensure!(!anybodys(&self.name), "notify and sound are there already: a job names them as they are");
        ensure!(KINDS.contains(&self.kind.as_str()), "kind: {}", KINDS.join(", "));
        ensure!(!self.on.is_empty(), "on: at least one of {}", EVENTS.join(", "));
        for e in &self.on {
            ensure!(EVENTS.contains(&e.as_str()), "there is no event '{e}': {}", EVENTS.join(", "))
        }
        ensure!((1.0..=600.0).contains(&self.timeout), "timeout: 1 to 600 seconds");
        ensure!(self.retries <= 5, "retries: 0 to 5");
        match self.kind.as_str() {
            "script" => {
                ensure!(self.path.starts_with('/'), "path: the script, from the root of the disk");
                ensure!(self.args.len() <= 32 && self.args.iter().all(|a| a.len() <= 4096 && !a.contains('\0')), "args: up to 32 texts")
            }
            "webhook" => drop(host(&self.url)?),
            "sound" => ensure!(sounds().contains(&self.sound), "sound: {}", sounds().join(", ")),
            _ => {}
        }
        Ok(())
    }
    /// What it is, for a person who reviews it and for whether it is still that. Empty: its program cannot be read, and what cannot be read is not reviewed.
    pub fn hash(&self) -> String {
        self.read().0
    }
    /// The same, with what its script says: read once, so that the two are of one text.
    pub fn read(&self) -> (String, Option<Vec<u8>>) {
        // (a path that names a pipe or a device is not waited for)
        let text = if self.kind == "script" { pn_base::bounded::read(Path::new(&self.path), pn_base::bounded::DOCUMENT).ok() } else { None };
        if text.is_none() && self.kind == "script" {
            return (String::new(), None);
        }
        let script = text.as_ref().map_or(String::new(), |b| plain::mark(b));
        (plain::mark(json!([Hook { by: String::new(), reviewed: String::new(), ..self.clone() }, script]).to_string().as_bytes()), text)
    }
    /// What its script says, as a person reads it.
    pub fn text(&self, b: Option<Vec<u8>>) -> String {
        match b.map(String::from_utf8) {
            None => "it cannot be read".into(),
            Some(Ok(t)) if t.chars().count() <= 4000 => t,
            Some(Ok(t)) => format!("{} letters: open {} to read it", t.chars().count(), self.path),
            Some(Err(e)) => format!("a program of {} bytes", e.as_bytes().len()),
        }
    }
    /// What it does, in a line, as a person reads it before they find it good: with what hides in it written out, and where one argument ends.
    pub fn what(&self) -> String {
        let one = |a: &String| {
            let a = plain::line(a);
            if a.is_empty() || a.contains([' ', '\'', '"']) { format!("'{a}'") } else { a }
        };
        match self.kind.as_str() {
            "script" => std::iter::once(format!("runs {}", plain::line(&self.path))).chain(self.args.iter().map(one)).collect::<Vec<_>>().join(" "),
            "webhook" => format!("sends the job to {}", plain::line(&self.url)),
            "sound" => format!("plays {}", plain::line(&self.sound)),
            _ => "shows a notification".into(),
        }
    }
    /// When it runs, and for which renders: read with what it does, before it is found good.
    pub fn when(&self) -> String {
        let of = match self.renders() {
            Some(true) => ", for every render, also of agents",
            Some(false) => ", for renders that you name it for",
            None => "",
        };
        // (said of one for both: else it is read as if it ran for those renders alone)
        let projects = if !of.is_empty() && self.on.iter().any(|e| e.starts_with("project.")) { ", and for every project" } else { "" };
        format!("on {}{of}{projects}", self.on.join(", "))
    }
    /// It runs around every render (true), or around those that name it; None: it has nothing to do with renders.
    pub fn renders(&self) -> Option<bool> {
        self.on.iter().any(|e| e.starts_with("render.")).then_some(self.all_jobs)
    }
    /// The same for everybody. (The address of a webhook is a key: whoever has it writes in the person's name there.)
    pub fn what_of_it(&self) -> String {
        Hook { url: place(&self.url), ..self.clone() }.what()
    }
    /// Nothing but this Mac is reached by it, and nothing of the person runs.
    pub(crate) fn harmless(&self) -> bool {
        matches!(self.kind.as_str(), "notify" | "sound")
    }
    /// Why it does not run.
    pub fn held(&self) -> Option<String> {
        self.as_reviewed().err()
    }
    /// What its script says, when it is what was reviewed: that text is what runs.
    fn as_reviewed(&self) -> Result<Option<Vec<u8>>, String> {
        let (hash, text) = self.read();
        if self.harmless() || !self.reviewed.is_empty() && self.reviewed == hash {
            return Ok(text);
        }
        Err(match self.reviewed.is_empty() {
            _ if hash.is_empty() => format!("hook '{}': {} cannot be read, or is larger than {} MB, and what cannot be read is not reviewed", self.name, self.path, pn_base::bounded::DOCUMENT >> 20),
            true => format!("hook '{}' was not reviewed on this Mac: {}", self.name, self.what_of_it()),
            false => format!("hook '{}' is another one than the one that was reviewed (it or its script was changed)", self.name),
        })
    }
}
/// The sounds of the system.
pub fn sounds() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(SOUNDS).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".aiff").map(str::to_string)).collect();
    v.sort();
    v
}
const SOUNDS: &str = "/System/Library/Sounds";
#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    hooks: Vec<Hook>,
}
const FORMAT: &str = "pounce-hooks";
pub fn path() -> PathBuf {
    support_dir().join("Hooks.json")
}
pub fn all() -> Result<Vec<Hook>> {
    let b = match std::fs::read(path()) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => bail!("{} cannot be read: {e}", path().display()),
    };
    let mut f: File = serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", path().display()))?;
    ensure!(f.format == FORMAT && f.version <= 1, "the hooks were made by a newer Pounce");
    f.hooks.iter_mut().for_each(|h| h.by = activity::apart(std::mem::take(&mut h.by)));
    Ok(f.hooks)
}
/// The hooks of an agent that is gone (`gone`: who made something, without it): they do nothing before a person reviews them anew.
pub(crate) fn orphaned(gone: &dyn Fn(&str, &str, &str) -> Option<String>) -> Result<()> {
    let mut v = all()?;
    let mut any = false;
    for h in &mut v {
        if let Some(by) = gone(&h.by, &h.name, "") {
            (h.by, any) = (by, true);
            h.reviewed.clear()
        }
    }
    if any { store(v) } else { Ok(()) }
}
pub fn store(hooks: Vec<Hook>) -> Result<()> {
    ensure!(hooks.len() <= MOST, "up to {MOST} hooks");
    if let Some(d) = path().parent() {
        std::fs::create_dir_all(d)?
    }
    write_atomic(&path(), &serde_json::to_vec_pretty(&File { format: FORMAT.into(), version: 1, hooks })?)
}
/// What one run came to.
#[derive(Clone, Debug, Serialize)]
pub struct Ran {
    pub n: u64,
    pub at: u64,
    pub hook: String,
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<Id>,
    pub ok: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    pub attempts: u32,
    pub ms: u64,
}
/// Events whose hooks run at one time, and those of `render.before`, for which a render waits; the others stand in line, up to so many.
const AT_ONCE: usize = 4;
const AT_ONCE_BEFORE: usize = 8;
const IN_LINE: usize = 200;
/// What is to be done around an event.
struct Work {
    /// Its number: they are counted as they come.
    n: u64,
    event: &'static str,
    hooks: Vec<Hook>,
    body: Value,
    job: Option<Id>,
    /// Told when it is over.
    over: std::sync::mpsc::Sender<()>,
    /// The render that waited for it waits no longer: what has not begun is not begun.
    late: Arc<AtomicBool>,
}
#[derive(Default)]
struct Line {
    waiting: VecDeque<Work>,
    at_once: usize,
}
/// The number of the last event of which nothing begins any more, and of which a hook by its name does not.
#[derive(Default)]
struct Stopped {
    all: u64,
    of: std::collections::HashMap<String, u64>,
}
/// What happened lately, what runs, and what the window has to show.
#[derive(Default)]
pub struct Hooks {
    log: Mutex<VecDeque<Ran>>,
    n: AtomicU64,
    /// Events whose hooks run or stand in line.
    running: AtomicUsize,
    line: Mutex<Line>,
    /// Events that have come (`Work::n`), and what was stopped of them.
    came: AtomicU64,
    stopped: Mutex<Stopped>,
    /// Hooks that run at this moment, or wait for their next attempt: number, name, what ends it.
    now: Mutex<Vec<(u64, String, Arc<AtomicBool>)>>,
    notices: Mutex<VecDeque<(String, String)>>,
    wake: RwLock<Option<Box<dyn Fn() + Send + Sync>>>,
    opened: Mutex<(String, String)>,
    /// Each opening of a project: its mark, its file and its name when it was opened or saved.
    films: Mutex<std::collections::HashMap<String, [String; 3]>>,
    /// Jobs (project, id) whose hooks were named by the person when they were started (render.rs `theirs`).
    vouched: Mutex<std::collections::HashMap<(String, Id), bool>>,
}
impl Hooks {
    pub fn log(&self) -> Vec<Ran> {
        self.log.lock().iter().cloned().collect()
    }
    /// How many have run: nothing is looked at while it is the same.
    pub fn count(&self) -> u64 {
        self.n.load(Ordering::Acquire)
    }
    /// The names of those that run.
    pub fn running(&self) -> Vec<String> {
        self.now.lock().iter().map(|r| r.1.clone()).collect()
    }
    /// Those that run, or one of them by its name, are asked to end, and what stands in line does not begin, behind the same event or behind others; how many ran.
    pub fn stop(&self, name: Option<&str>) -> usize {
        let its = |n: &str| name.is_none_or(|x| x == n);
        {
            let mut s = self.stopped.lock();
            let came = self.came.load(Ordering::Acquire);
            match name {
                None => s.all = came,
                Some(n) => _ = s.of.insert(n.into(), came),
            }
        }
        self.now.lock().iter().filter(|r| its(&r.1)).map(|r| r.2.store(true, Ordering::Release)).count()
    }
    /// A hook of the event of this number was stopped before it began.
    fn was_stopped(&self, n: u64, hook: &str) -> bool {
        let s = self.stopped.lock();
        n <= s.all || s.of.get(hook).is_some_and(|x| n <= *x)
    }
    pub fn set_waker(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.wake.write() = Some(Box::new(f))
    }
    /// The hooks that a job names were named by the person (true), or by somebody else: an agent, a project from elsewhere. Said when it is started.
    pub(crate) fn vouch(&self, project: &str, job: Id, theirs: bool) {
        let mut v = self.vouched.lock();
        if v.len() > 4096 {
            v.clear()
        }
        v.insert((project.into(), job), theirs);
    }
    /// The hooks of a job that run: those that the person has named, and the notification and the sound, which reach nothing but this Mac.
    fn named<'a>(&self, project: &str, job: Id, named: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
        let theirs = self.vouched.lock().get(&(project.to_string(), job)).copied().unwrap_or(false);
        names(named).partition(|n| theirs || anybodys(n))
    }
    /// Notifications that nobody has shown yet.
    pub fn notices(&self) -> Vec<(String, String)> {
        self.notices.lock().drain(..).collect()
    }
    fn woken(&self) {
        if let Some(w) = &*self.wake.read() {
            w()
        }
    }
    fn note(&self, mut r: Ran) {
        r.n = self.n.fetch_add(1, Ordering::AcqRel) + 1;
        if !r.ok {
            logw!("hooks", "{} ({}): {}", r.hook, r.event, r.error)
        }
        let mut l = self.log.lock();
        l.push_back(r);
        if l.len() > 200 {
            l.pop_front();
        }
        drop(l);
        self.woken()
    }
}
/// The names in what a job says of its hooks.
pub(crate) fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').map(str::trim).filter(|n| !n.is_empty())
}
/// Anybody names these for a job: the notification and the sound reach nothing but this Mac.
pub(crate) fn anybodys(name: &str) -> bool {
    matches!(name, "notify" | "sound")
}
/// Of a hook that somebody else has named for a job.
const NOT_THEIRS: &str = "named for this job by somebody else than the person at this Mac (an agent, or a project from elsewhere): only the person names the hooks of a job. It was not run";
impl App {
    /// These were named by somebody else in what a job was made of (a draft, a preset, another job), and left out of it: said, as it is of one that does not run.
    pub(crate) fn hooks_left_out(&self, job: Id, names: &[String]) {
        if self.doors.open(Door::Hooks) {
            for n in names {
                self.hooks.note(Ran { n: 0, at: versions::unix_now(), hook: n.clone(), event: "render.before".into(), job: Some(job), ok: false, error: NOT_THEIRS.into(), attempts: 0, ms: 0 })
            }
        }
    }
}
/// Hooks of an event: those that a job names, and those of every job. (Named, but not there: said.)
fn of_event(event: &str, named: &str) -> (Vec<Hook>, Vec<String>) {
    let kept = all().unwrap_or_else(|e| {
        logw!("hooks", "{e:#}");
        vec![]
    });
    // (once, however often its name stands there)
    let mut names: Vec<&str> = vec![];
    self::names(named).for_each(|n| if !names.contains(&n) { names.push(n) });
    let mut v: Vec<Hook> = vec![];
    let mut none = vec![];
    for n in &names {
        match (*n, kept.iter().find(|h| h.name == *n)) {
            (_, Some(h)) if h.on.iter().any(|e| e == event) => v.push(h.clone()),
            (_, Some(_)) => {}
            // without being made
            ("notify" | "sound", None) if matches!(event, "render.after" | "render.failed") => v.push(Hook { name: n.to_string(), kind: n.to_string(), sound: "Glass".into(), ..Default::default() }),
            ("notify" | "sound", None) => {}
            _ => none.push(n.to_string()),
        }
    }
    let project = event.starts_with("project.");
    v.extend(kept.into_iter().filter(|h| (h.all_jobs || project) && h.on.iter().any(|e| e == event) && !names.contains(&h.name.as_str())));
    (v, none)
}
/// A job as a hook is told of it. `path` (and POUNCE_FILE) is a file that the render writes (render.before) or has written (render.after), of several the first one, and
/// `files` all of them; nothing where it wrote nothing: never only the name that a call gave, under which a sequence of pictures writes nothing (judged-eb44a8e0e-j 6).
pub fn job_json(s: &pn_engine::export::JobStatus) -> Value {
    let path = s.files.first().cloned().unwrap_or_default();
    json!({"id": s.id, "name": s.name, "path": path, "files": s.files, "state": s.state, "project": s.project_name, "frames": s.frames_total, "seconds": (s.elapsed * 1e3).round() / 1e3, "bytes": s.size, "error": s.error, "warnings": s.warnings})
}
/// What goes through Screen and camera recording, as the list of what is open says it: a recording, a live grade, a camera that is used from here.
pub const CAPTURE_WORDS: [&str; 4] = ["recording", "live grade", "camera", "deck"];
impl App {
    /// The hooks of the exporter and of the document: called once, when the application is made.
    pub(crate) fn hook_up(self: &Arc<App>) {
        use pn_engine::export::Around;
        // a recording and a live grade are said as long as they go on, and every camera and input that the switch allowed is closed when it is off
        let tell = |app: &App| {
            let words = [(app.engine.capture.busy(), CAPTURE_WORDS[0]), (app.engine.live_in.status().is_some(), CAPTURE_WORDS[1]), (app.engine.tether.status().is_some(), CAPTURE_WORDS[2]), (app.engine.decks.is_open(), CAPTURE_WORDS[3])];
            app.doors.tell(Door::Capture, &words.iter().filter(|w| w.0).map(|w| w.1).collect::<Vec<_>>().join(", "))
        };
        let weak = Arc::downgrade(self);
        self.engine.capture.on_change(move || {
            if let Some(app) = weak.upgrade() {
                tell(&app)
            }
        });
        let weak = Arc::downgrade(self);
        self.engine.live_in.on_change(move || {
            if let Some(app) = weak.upgrade() {
                tell(&app)
            }
        });
        let weak = Arc::downgrade(self);
        self.engine.tether.listen(move || {
            if let Some(app) = weak.upgrade() {
                tell(&app)
            }
        });
        let weak = Arc::downgrade(self);
        self.doors.listen(move || {
            if let Some(app) = weak.upgrade().filter(|a| !a.doors.open(Door::Capture) && (a.engine.capture.busy() || a.engine.live_in.status().is_some() || a.engine.tether.status().is_some() || a.engine.decks.is_open())) {
                sys::spawn("pounce.capture.end", sys::Qos::UserInitiated, move || {
                    app.engine.live_in.stop();
                    app.engine.tether.end();
                    app.engine.decks.end();
                    if app.engine.capture.busy() {
                        _ = app.engine.capture.stop()
                    }
                });
            }
        });
        // what is shown to others is said as long as it goes on, and ends when it is switched off
        let weak = Arc::downgrade(self);
        self.engine.live.on_change(move || {
            if let Some(app) = weak.upgrade() {
                app.doors.tell(Door::Streams, &app.engine.live.words())
            }
        });
        let weak = Arc::downgrade(self);
        self.doors.listen(move || {
            if let Some(app) = weak.upgrade().filter(|a| !a.doors.open(Door::Streams) && a.engine.live.on()) {
                sys::spawn("pounce.live.end", sys::Qos::UserInitiated, move || _ = app.engine.live.stop(None));
            }
        });
        let weak = Arc::downgrade(self);
        self.engine.exporter.set_around(Arc::new(move |when, st, named, cancelled| {
            let Some(app) = weak.upgrade() else { return };
            let event = match (when, st.state) {
                (Around::Before, _) => "render.before",
                (_, JobState::Done) => "render.after",
                (_, JobState::Cancelled) => "render.cancelled",
                (_, JobState::Failed) => "render.failed",
                _ => return,
            };
            // (what somebody else has named for a job is said once, and not run)
            let (named, not) = app.hooks.named(&st.project, st.id, named);
            if when == Around::Before && !crate::doors::held(Door::Hooks) && app.doors.open(Door::Hooks) {
                for n in not {
                    app.hooks.note(Ran { n: 0, at: versions::unix_now(), hook: n.into(), event: event.into(), job: Some(st.id), ok: false, error: NOT_THEIRS.into(), attempts: 0, ms: 0 })
                }
            }
            app.around(event, json!({"job": job_json(st)}), Some(st.id), &named.join(","), when == Around::Before, cancelled)
        }));
    }
    /// Runs the hooks of an event. `wait`: until they have ended, or their time is over, or nobody wants it any more.
    pub(crate) fn around(self: &Arc<App>, event: &'static str, what: Value, job: Option<Id>, named: &str, wait: bool, cancelled: &dyn Fn() -> bool) {
        // (nothing is even read while they are off and none is asked for)
        if crate::doors::held(Door::Hooks) {
            return;
        }
        if !self.doors.open(Door::Hooks) {
            for n in names(named).filter(|_| event == "render.before") {
                self.hooks.note(Ran { n: 0, at: versions::unix_now(), hook: n.into(), event: event.into(), job, ok: false, error: "hooks are off on this Mac (Settings > Connections)".into(), attempts: 0, ms: 0 })
            }
            return;
        }
        let (hooks, none) = of_event(event, named);
        if event == "render.before" {
            for n in none {
                self.hooks.note(Ran { n: 0, at: versions::unix_now(), hook: n.clone(), event: event.into(), job, ok: false, error: format!("there is no hook '{n}' on this Mac"), attempts: 0, ms: 0 })
            }
        }
        if hooks.is_empty() {
            return;
        }
        let mut body = json!({"event": event, "at": versions::unix_now(), "pounce": env!("CARGO_PKG_VERSION")});
        for (k, v) in what.as_object().into_iter().flatten() {
            body[k] = v.clone()
        }
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let longest = hooks.iter().map(|h| h.timeout).sum::<f64>();
        let late = Arc::new(AtomicBool::new(false));
        let n = self.hooks.came.fetch_add(1, Ordering::AcqRel) + 1;
        self.in_line(Work { n, event, hooks, body, job, over: tx, late: late.clone() });
        if wait {
            // a hook is given its time once; what it does with it is its own matter
            let end = Instant::now() + Duration::from_secs_f64(longest + 1.0);
            while Instant::now() < end && !cancelled() {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
            }
            late.store(true, Ordering::Release)
        }
    }
    /// A few events at one time, whoever causes how many; the others wait for their turn.
    fn in_line(self: &Arc<App>, w: Work) {
        let before = w.event == "render.before";
        let mut l = self.hooks.line.lock();
        // a project that is saved again before its hooks have begun: they run once, for what it is then
        if w.event.starts_with("project.") && let Some(x) = l.waiting.iter_mut().find(|x| x.event == w.event && x.body["project"] == w.body["project"]) {
            (x.n, x.hooks, x.body) = (w.n, w.hooks, w.body);
            return;
        }
        if l.waiting.len() >= IN_LINE {
            drop(l);
            for h in w.hooks {
                self.hooks.note(Ran { n: 0, at: versions::unix_now(), hook: h.name, event: w.event.into(), job: w.job, ok: false, error: format!("the hooks of {IN_LINE} events wait already. It was not run"), attempts: 0, ms: 0 })
            }
            return;
        }
        self.hooks.running.fetch_add(1, Ordering::AcqRel);
        if l.at_once >= if before { AT_ONCE_BEFORE } else { AT_ONCE } {
            return if before { l.waiting.push_front(w) } else { l.waiting.push_back(w) };
        }
        l.at_once += 1;
        drop(l);
        let app = self.clone();
        sys::spawn("pounce.hooks", sys::Qos::Utility, move || {
            let mut next = Some(w);
            while let Some(w) = next {
                app.work(w);
                let mut l = app.hooks.line.lock();
                next = l.waiting.pop_front();
                if next.is_none() {
                    l.at_once -= 1
                }
            }
        });
    }
    fn work(&self, w: Work) {
        let late = w.late.load(Ordering::Acquire);
        for h in &w.hooks {
            // (somebody has stopped it: they know)
            if self.hooks.was_stopped(w.n, &h.name) {
                continue;
            }
            let t = Instant::now();
            let mut attempts = 0;
            let r = if late { Err(anyhow!("its turn came too late: the render has begun. It was not run")) } else { one(self, h, Some(w.n), w.event, &w.body, &mut attempts) };
            self.hooks.note(Ran { n: 0, at: versions::unix_now(), hook: h.name.clone(), event: w.event.into(), job: w.job, ok: r.is_ok(), error: r.err().map_or(String::new(), |e| format!("{e:#}")), attempts, ms: t.elapsed().as_millis() as u64 })
        }
        self.hooks.running.fetch_sub(1, Ordering::AcqRel);
        let _ = w.over.send(());
    }
    /// A project was opened or saved.
    pub fn project_event(self: &App, event: &'static str) {
        let p = self.project();
        let was = self.hooks.films.lock().insert(self.engine.doc.opening(), [p.uuid.clone(), p.path.clone(), p.name.clone()]);
        if event == "project.saved" {
            tools::render_saved(self, was)
        }
        if !self.doors.open(Door::Hooks) {
            return;
        }
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else { return };
        // (told by the command and by the window: once. What has no file yet was not opened)
        let key = (p.path.clone(), self.engine.doc.opening());
        if event == "project.opened" && (p.path.is_empty() || std::mem::replace(&mut *self.hooks.opened.lock(), key.clone()) == key) {
            return;
        }
        me.around(event, json!({"project": {"name": p.name, "path": p.path}}), None, "", false, &|| false)
    }
    /// Waits until everything was done around the renders that have ended; false: the time was too short.
    pub fn hooks_settle(&self, time: Duration) -> bool {
        let end = Instant::now() + time;
        while !self.engine.exporter.told_around() || self.hooks.running.load(Ordering::Acquire) > 0 {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        true
    }
    /// One hook at once, as a rehearsal of what it does.
    pub(crate) fn hook_test(&self, h: &Hook) -> Ran {
        let body = json!({"event": "test", "at": versions::unix_now(), "pounce": env!("CARGO_PKG_VERSION"), "job": {"id": 0, "name": "Test", "path": "", "files": [], "state": "Done", "project": "", "frames": 0, "seconds": 0, "bytes": 0, "error": "", "warnings": []}});
        let t = Instant::now();
        let mut attempts = 0;
        let r = one(self, h, None, "test", &body, &mut attempts);
        let ran = Ran { n: 0, at: versions::unix_now(), hook: h.name.clone(), event: "test".into(), job: None, ok: r.is_ok(), error: r.err().map_or(String::new(), |e| format!("{e:#}")), attempts, ms: t.elapsed().as_millis() as u64 };
        self.hooks.note(ran.clone());
        ran
    }
}
/// It runs as it was reviewed, while hooks are on: looked at before each attempt. What its script says.
fn may(app: &App, h: &Hook) -> Result<Option<Vec<u8>>> {
    ensure!(app.doors.open(Door::Hooks), "hooks were switched off; it was not run again");
    h.as_reviewed().map_err(|why| anyhow!("{why}; a person reviews it (Settings, Hooks). It was not run"))
}
/// A hook that runs, as long as it does, or is about to be tried again: in the list of those, and in the words of the switch.
struct Going {
    app: Arc<App>,
    n: u64,
    stop: Arc<AtomicBool>,
}
impl Going {
    fn new(app: &App, name: &str) -> Option<Going> {
        static N: AtomicU64 = AtomicU64::new(0);
        let g = Going { app: app.me.get()?.upgrade()?, n: N.fetch_add(1, Ordering::AcqRel), stop: Default::default() };
        app.hooks.now.lock().push((g.n, name.into(), g.stop.clone()));
        g.tell();
        // (Stop is beside its name as long as it runs)
        app.hooks.woken();
        Some(g)
    }
    fn tell(&self) {
        let mut l = self.app.hooks.running();
        l.sort();
        l.dedup();
        self.app.doors.tell(Door::Hooks, &l.join(", "))
    }
    /// Why it is to end now.
    fn ends(&self) -> Option<&'static str> {
        if self.stop.load(Ordering::Acquire) {
            Some("it was stopped")
        } else if !self.app.doors.open(Door::Hooks) {
            Some("hooks were switched off")
        } else {
            None
        }
    }
}
impl Drop for Going {
    fn drop(&mut self) {
        self.app.hooks.now.lock().retain(|r| r.0 != self.n);
        self.tell();
        self.app.hooks.woken()
    }
}
/// `n`: the number of the event that it belongs to.
fn one(app: &App, h: &Hook, n: Option<u64>, event: &str, body: &Value, attempts: &mut u32) -> Result<()> {
    let mut text = may(app, h)?;
    // it is among those that run from here to its end, with the rests between its attempts; and what was stopped before that does not begin (looked at in this order: nothing falls between)
    let going = if h.kind == "notify" { None } else { Going::new(app, &h.name).map(Arc::new) };
    ensure!(!n.is_some_and(|n| app.hooks.was_stopped(n, &h.name)), "it was stopped; it was not run");
    match h.kind.as_str() {
        "notify" => {
            *attempts = 1;
            let j = &body["job"];
            let name = j["path"].as_str().map(|p| file_name(p).to_string()).filter(|n| !n.is_empty()).or_else(|| j["name"].as_str().map(str::to_string)).or_else(|| body["project"]["name"].as_str().map(str::to_string)).unwrap_or_default();
            let words = match event {
                "render.before" => "Render begins",
                "render.after" => "Render done",
                "render.failed" => "Render failed",
                "render.cancelled" => "Render cancelled",
                "project.opened" => "Project opened",
                "project.saved" => "Project saved",
                _ => "Test",
            };
            app.hooks.notices.lock().push_back((words.into(), name));
            app.hooks.woken();
            return Ok(());
        }
        "sound" => {
            *attempts = 1;
            // (what must be silent is)
            if std::env::var("POUNCE_AUDIO").is_ok_and(|v| v == "null") {
                return Ok(());
            }
            let f = Path::new(SOUNDS).join(format!("{}.aiff", h.sound));
            let c = Command::new("/usr/bin/afplay").arg(f).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("the sound cannot be played")?;
            return wait(c, Duration::from_secs(10), &[], going).map(drop);
        }
        _ => {}
    }
    let mut last = Ok(());
    for k in 0..=h.retries {
        if k > 0 {
            let end = Instant::now() + Duration::from_millis(250 << k.min(5));
            while Instant::now() < end && app.doors.open(Door::Hooks) && going.as_ref().is_none_or(|g| g.ends().is_none()) {
                std::thread::sleep(Duration::from_millis(50))
            }
            text = may(app, h)?;
            ensure!(going.as_ref().is_none_or(|g| g.ends().is_none()), "it was stopped; it was not run again");
        }
        *attempts = k + 1;
        let going = going.clone();
        last = if h.kind == "script" { script(h, text.as_deref().unwrap_or_default(), event, body, going) } else { webhook(h, event, body, going) };
        if last.is_ok() {
            return Ok(());
        }
        // what was not let run in time is not run a second time while it may still go on, and what somebody has stopped is not begun anew
        let asked = |e: &AnyError| e.to_string().contains(STOPPED);
        if last.as_ref().err().is_some_and(|e| e.to_string().contains("did not end") && h.kind == "script" || asked(e)) {
            break;
        }
    }
    last
}
/// Of the environment of Pounce what a program needs, and nothing else (no proxies, no keys).
pub(crate) fn bare(c: &mut Command) {
    c.env_clear();
    for k in ["PATH", "HOME", "LANG", "TMPDIR", "USER", "SHELL"] {
        if let Some(v) = std::env::var_os(k) {
            c.env(k, v);
        }
    }
}
/// A script as it was reviewed, beside itself under a name that nobody knows, for as long as it runs (in Pounce's own folder, where nothing can be written there): a shell
/// reads its script as it goes, and what is written into the file meanwhile was not reviewed. What lies beside it is found as before. (A program that macOS loads is held
/// to its signature by macOS, and runs where it lies.)
fn copy(h: &Hook, text: &[u8]) -> Result<Option<pn_base::output::Output>> {
    use std::os::unix::fs::PermissionsExt;
    const LOADED: [[u8; 4]; 4] = [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe], [0xca, 0xfe, 0xba, 0xbf], [0xce, 0xfa, 0xed, 0xfe]];
    if LOADED.iter().any(|m| text.starts_with(m)) {
        return Ok(None);
    }
    ensure!(std::fs::metadata(&h.path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0), "{} cannot be run: it is no program (chmod +x)", h.path);
    let name = format!("{}.{}", file_name(&h.path), sys::unguessable::<16>().map(|b| format!("{b:02x}")).concat());
    let beside = Path::new(&h.path).parent().context("the script has no folder")?;
    // (the person has put the script there, and has reviewed it)
    let mut o = ground::by(ground::Hand::Person, || pn_base::output::Output::create(&beside.join(&name), Taken::Fail)).or_else(|_| {
        let d = support_dir().join("Running hooks");
        std::fs::create_dir_all(&d)?;
        pn_base::output::Output::own(&d.join(&name), Taken::Fail)
    })?;
    o.write_all(text)?;
    std::fs::set_permissions(o.temporary(), std::fs::Permissions::from_mode(0o700))?;
    Ok(Some(o))
}
fn script(h: &Hook, text: &[u8], event: &str, body: &Value, going: Option<Arc<Going>>) -> Result<()> {
    use std::os::unix::process::CommandExt;
    // (it goes when this is over)
    let copy = copy(h, text)?;
    let text = body.to_string();
    let mut c = Command::new(copy.as_ref().map_or(Path::new(&h.path), |c| c.temporary()));
    bare(&mut c);
    // (under its own name)
    c.env("POUNCE_SCRIPT", &h.path);
    c.args(&h.args);
    c.env("POUNCE_EVENT", event).env("POUNCE_FILE", body["job"]["path"].as_str().unwrap_or("")).env("POUNCE_JOB", body["job"]["id"].to_string());
    // a group of its own: what it starts is asked to end with it
    c.process_group(0).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let child = c.spawn().with_context(|| format!("{} cannot be run", h.path))?;
    let (code, said) = wait(child, Duration::from_secs_f64(h.timeout), text.as_bytes(), going)?;
    ensure!(code == 0, "{} ended with {code}{}", h.path, if said.is_empty() { String::new() } else { format!(": {said}") });
    Ok(())
}
fn webhook(h: &Hook, event: &str, body: &Value, going: Option<Arc<Going>>) -> Result<()> {
    let (_, here) = host(&h.url)?;
    let t = h.timeout.to_string();
    let mut c = Command::new("/usr/bin/curl");
    bare(&mut c);
    // (-q: no file of settings; no redirects, nothing that stands for several addresses: what was reviewed is this one)
    c.args(["-q", "--globoff", "--silent", "--show-error", "--fail", "--max-redirs", "0", "--noproxy", "localhost,127.0.0.1,::1", "--proto", if here { "=http,https" } else { "=https" }, "--max-time", &t, "--connect-timeout", &t]);
    c.args(["-H", "Content-Type: application/json", "-H", "User-Agent: Pounce", "-H", &format!("X-Pounce-Event: {event}"), "--data-binary", "@-", "-o", "/dev/null", "-w", "%{stderr}status %{http_code}", "--url", &h.url]);
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let child = c.spawn().context("curl of the system cannot be run")?;
    let (code, said) = wait(child, Duration::from_secs_f64(h.timeout + 2.0), body.to_string().as_bytes(), going)?;
    // (elsewhere, as a redirect says, is not where it was reviewed to go)
    let status = said.rsplit_once("status ").and_then(|s| s.1.trim().parse::<u16>().ok()).unwrap_or(0);
    ensure!(code == 0 && (200..300).contains(&status), "{}: {}", place(&h.url), if code == 0 || said.starts_with("status") { format!("answered {status}") } else { said });
    Ok(())
}
/// Of what was asked to end before its time.
const STOPPED: &str = "; it was asked to end";
/// Its end: the code and what it complained of. After its time, or when somebody wants it to end, it is asked to (never killed: it may be in the middle of something), and
/// not waited for; it stays in the list of those that run as long as it goes on, and one that does not listen is said.
fn wait(mut c: Child, time: Duration, input: &[u8], going: Option<Arc<Going>>) -> Result<(i32, String)> {
    let end = Instant::now() + time;
    let (mut to, bytes) = (c.stdin.take(), input.to_vec());
    let writer = std::thread::spawn(move || {
        if let Some(to) = &mut to {
            let _ = to.write_all(&bytes);
        }
    });
    let from = c.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        if let Some(f) = from {
            let _ = f.take(16 << 10).read_to_end(&mut b);
        }
        let _ = tx.send(String::from_utf8_lossy(&b).trim().chars().take(400).collect::<String>());
    });
    let why = loop {
        if let Some(s) = c.try_wait()? {
            let said = rx.recv_timeout(Duration::from_millis(200)).unwrap_or_default();
            use std::os::unix::process::ExitStatusExt;
            return Ok((s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)), said));
        }
        if Instant::now() >= end {
            break format!("it did not end within {} s and was asked to", time.as_secs_f64());
        }
        if let Some(w) = going.as_ref().and_then(|g| g.ends()) {
            break format!("{w}{STOPPED}");
        }
        std::thread::sleep(Duration::from_millis(10))
    };
    let group = format!("-{}", c.id());
    let _ = Command::new("/bin/kill").args(["-TERM", &group]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = Command::new("/bin/kill").args(["-TERM", &c.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    std::thread::spawn(move || {
        let until = Instant::now() + LISTENS;
        while Instant::now() < until && matches!(c.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20))
        }
        if let (Ok(None), Some(g)) = (c.try_wait(), &going) {
            let hook = g.app.hooks.now.lock().iter().find(|r| r.0 == g.n).map_or(String::new(), |r| r.1.clone());
            g.app.hooks.note(Ran { n: 0, at: versions::unix_now(), hook, event: String::new(), job: None, ok: false, error: format!("it was asked to end and goes on (process {})", c.id()), attempts: 0, ms: 0 })
        }
        let _ = c.wait();
        drop((writer, going))
    });
    bail!("{why}")
}
/// How long what was asked to end has for it before it is said that it goes on.
const LISTENS: Duration = Duration::from_secs(5);
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        assert_eq!(host("https://example.com:8443/x?y").unwrap(), ("example.com".into(), false));
        assert_eq!(host("http://127.0.0.1:99/x").unwrap(), ("127.0.0.1".into(), true));
        assert_eq!(host("http://[::1]:99/x").unwrap(), ("::1".into(), true));
        for bad in ["http://example.com/", "http://localhost.example.com/", "http://127.0.0.1.example.com", "ftp://example.com", "file:///etc/passwd", "https://", "https://u:p@example.com", "https://a b", "example.com", "http://localhost@example.com/", "http://localhost:{1/,x@example.com}/", "http://localhost\\@example.com/", "http://localhost:80x/", "http://localhost:99999/", "http://[::1]x/", "http://[::1%25x]/", "https://a;b/"] {
            assert!(host(bad).is_err(), "{bad}");
        }
    }
}
