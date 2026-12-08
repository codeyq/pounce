//! What macOS has to give before something can be done: speech recognition and a language of it, the microphone, cameras, the screen, files in folders that it asks about.
//! Whoever began what needs it (the person in the window, an agent, the assistant), the person at this Mac is asked in the window (`Gate::lacks`), and whoever began it
//! waits for the answer. Nobody answers for them, and nothing is asked for before something needs it.
use crate::*;
use pn_speech::{Access, Language, Recogniser, State};
use std::path::{Path, PathBuf};

/// What macOS has a switch for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    Speech,
    Microphone,
    Camera,
    Screen,
}
impl Thing {
    pub fn id(self) -> &'static str {
        ["speech", "microphone", "camera", "screen"][self as usize]
    }
    /// For an agent.
    pub fn en(self) -> &'static str {
        ["speech recognition", "the microphone", "the camera", "recording of the screen"][self as usize]
    }
    /// Its page of System Settings › Privacy & Security: what it is called, and what System Settings knows it by.
    pub fn page(self) -> &'static str {
        ["Speech Recognition", "Microphone", "Camera", "Screen & System Audio Recording"][self as usize]
    }
    pub fn anchor(self) -> &'static str {
        ["Privacy_SpeechRecognition", "Privacy_Microphone", "Privacy_Camera", "Privacy_ScreenCapture"][self as usize]
    }
}
/// Folders and disks that macOS asks about before a program reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Desktop,
    Documents,
    Downloads,
    /// iCloud Drive, and what other services keep there.
    Cloud,
    /// A disk that can be taken away, or one of the network, by its name.
    Disk(String),
}
impl Place {
    pub fn of(path: &Path) -> Option<Place> {
        Place::within(&home_dir(), path)
    }
    fn within(home: &Path, path: &Path) -> Option<Place> {
        if let Ok(p) = path.strip_prefix("/Volumes") {
            return p.components().next().map(|n| Place::Disk(n.as_os_str().to_string_lossy().into_owned()));
        }
        let p = path.strip_prefix(home).ok()?;
        [("Desktop", Place::Desktop), ("Documents", Place::Documents), ("Downloads", Place::Downloads), ("Library/Mobile Documents", Place::Cloud), ("Library/CloudStorage", Place::Cloud)].into_iter().find(|x| p.starts_with(x.0)).map(|x| x.1)
    }
    pub fn en(&self) -> String {
        match self {
            Place::Desktop => "the Desktop".into(),
            Place::Documents => "the folder Documents".into(),
            Place::Downloads => "the folder Downloads".into(),
            Place::Cloud => "iCloud Drive".into(),
            Place::Disk(n) => format!("the disk '{n}'"),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Lack {
    /// Nobody was asked yet: macOS does when the person says so.
    NotAsked(Thing),
    /// Switched off in System Settings.
    Refused(Thing),
    /// Forbidden by whoever manages this Mac.
    Restricted(Thing),
    /// The language is not on this Mac; those that are. `unlike`: it was listened to in that one, and it is another.
    Language { missing: Language, instead: Vec<Language>, unlike: Option<Language> },
    /// Files that macOS keeps from Pounce.
    Files(Place),
}
impl Lack {
    /// What is asked about once: each permission is one thing, every language another, and every folder.
    pub fn key(&self) -> String {
        match self {
            Lack::Language { missing, .. } => format!("language {}", missing.id),
            Lack::Files(p) => format!("files {p:?}"),
            Lack::NotAsked(t) | Lack::Refused(t) | Lack::Restricted(t) => t.id().into(),
        }
    }
    /// What it is, for an agent.
    pub fn en(&self) -> String {
        match self {
            Lack::Language { missing, instead, unlike } => {
                let l: Vec<&str> = instead.iter().map(|l| l.id.as_str()).collect();
                let here = if l.is_empty() { "no language is on this Mac yet".into() } else { format!("language={} would do now", l.join(" or ")) };
                let why = unlike.as_ref().map_or(String::new(), |u| format!(": it does not sound like {}", u.en));
                format!("{} ({}) for speech recognition, which is not on this Mac ({here}){why}", missing.en, missing.id)
            }
            Lack::Files(p) => format!("access to {}, which macOS keeps from Pounce", p.en()),
            Lack::NotAsked(t) | Lack::Refused(t) | Lack::Restricted(t) => t.en().into(),
        }
    }
    /// Where the person changes it.
    pub fn page(&self) -> String {
        match self {
            Lack::Language { .. } => "System Settings › Keyboard › Dictation".into(),
            Lack::Files(_) => "System Settings › Privacy & Security › Files & Folders".into(),
            Lack::NotAsked(t) | Lack::Refused(t) | Lack::Restricted(t) => format!("System Settings › Privacy & Security › {}", t.page()),
        }
    }
    /// The same as System Settings knows it.
    pub fn pane(&self) -> String {
        match self {
            Lack::Language { .. } => "com.apple.Keyboard-Settings.extension?Dictation".into(),
            Lack::Files(_) => "com.apple.settings.PrivacySecurity.extension?Privacy_FilesAndFolders".into(),
            Lack::NotAsked(t) | Lack::Refused(t) | Lack::Restricted(t) => format!("com.apple.settings.PrivacySecurity.extension?{}", t.anchor()),
        }
    }
}
/// The error of a call of the person's own that came to nothing by what they said themselves: nobody tells them.
pub const OWN_NO: &str = "cancelled: not now";
/// They were asked, and it is still not there.
fn still(app: &App, c: &Ctx, say: &str) -> AnyError {
    if app.activity.caller(c).is_empty() { anyhow!("{OWN_NO}") } else { anyhow!("{say} (the person at this Mac was asked just now)") }
}
/// Whether it is there by now.
#[derive(Clone)]
pub struct There(Arc<dyn Fn() -> bool + Send + Sync>);
impl There {
    pub fn now(&self) -> bool {
        (self.0)()
    }
}
impl std::fmt::Debug for There {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("There")
    }
}
/// Somebody needs something of macOS.
#[derive(Clone, Debug)]
pub struct Want {
    /// The agent by its name; empty: the person at this Mac.
    pub who: String,
    /// The recordings that are to become text, the files that are to be read, by their names.
    pub what: Vec<String>,
    pub lack: Lack,
    /// What is said where nobody can be asked.
    pub say: String,
    /// What was begun goes on by itself as soon as it is there, also when the person had to go to System Settings for it. None: they begin it again (nothing is recorded
    /// at a moment that nobody chose).
    pub there: Option<There>,
    /// It is a job: whoever called can wait for minutes.
    pub job: bool,
}
impl Want {
    fn of(what: &[String], lack: Lack, say: String, there: Option<There>) -> Want {
        Want { who: String::new(), what: what.to_vec(), lack, say, there, job: false }
    }
}

// ------------------------------------------------------------------ devices and files
/// What this Mac lets Pounce use, and its own question. A test puts another one in its place (`App::mac`).
pub trait Mac: Send + Sync {
    /// What was decided. Asks nobody. (Speech: `pn_speech::Recogniser::access`.)
    fn access(&self, t: Thing) -> Access;
    /// Why the person cannot be asked from this process.
    fn can_ask(&self, t: Thing) -> std::result::Result<(), &'static str>;
    /// The system's own question, if it has not been answered. Only when the person has pressed a button for it.
    fn ask(&self, t: Thing, done: Box<dyn Fn() + Send + Sync>);
    /// Whether a file or folder can be read: it is opened for that.
    fn reads(&self, path: &Path) -> std::io::Result<()>;
    /// Where it lies, if macOS asks about that.
    fn place(&self, path: &Path) -> Option<Place> {
        Place::of(path)
    }
    /// This is the Mac that Pounce runs on.
    fn real(&self) -> bool {
        false
    }
}
pub struct ThisMac;
impl Mac for ThisMac {
    fn access(&self, t: Thing) -> Access {
        use pn_audio::device::input::{self, Permission as Mic};
        use pn_media::capture::{self as eye, Permission as Eye};
        match t {
            Thing::Speech => pn_speech::recogniser().access(),
            Thing::Microphone => match input::permission() {
                Mic::Granted => Access::Allowed,
                Mic::Denied => Access::Refused,
                _ => Access::NotAsked,
            },
            Thing::Camera => match eye::camera_permission() {
                Eye::Granted => Access::Allowed,
                Eye::Denied => Access::Refused,
                _ => Access::NotAsked,
            },
            // (macOS does not say whether anybody was asked)
            Thing::Screen if eye::may_see_screen() => Access::Allowed,
            Thing::Screen => Access::Refused,
        }
    }
    fn can_ask(&self, t: Thing) -> std::result::Result<(), &'static str> {
        use pn_audio::device::input::{self, Permission as Mic};
        use pn_media::capture::{self as eye, Permission as Eye};
        let app = match t {
            Thing::Speech => return pn_speech::recogniser().can_ask(),
            Thing::Microphone => input::permission() != Mic::NotTheApp,
            Thing::Camera => eye::camera_permission() != Eye::NotTheApp,
            Thing::Screen => pn_base::person::devices(),
        };
        if app { Ok(()) } else { Err("this is not the Pounce application: open Pounce from the Finder") }
    }
    fn ask(&self, t: Thing, done: Box<dyn Fn() + Send + Sync>) {
        match t {
            Thing::Speech => {}
            Thing::Microphone => pn_audio::device::input::request_permission(move |_| done()),
            Thing::Camera => pn_media::capture::ask_for_camera(),
            // (it puts Pounce into the list of System Settings, where it is switched on)
            Thing::Screen => _ = pn_media::capture::ask_for_screen(),
        }
    }
    fn reads(&self, path: &Path) -> std::io::Result<()> {
        // (what Cargo starts opens nothing of the person's for this)
        if !pn_base::person::devices() {
            return Ok(());
        }
        match std::fs::metadata(path)? {
            m if m.is_dir() => std::fs::read_dir(path).map(drop),
            m if m.is_file() => std::fs::File::open(path).map(drop),
            _ => Ok(()),
        }
    }
    fn real(&self) -> bool {
        true
    }
}
/// A device may be used, or the person is asked for it. `stand_in`: none of this Mac is opened.
pub(crate) fn device(app: &App, c: &Ctx, t: Thing, stand_in: bool) -> Result<()> {
    let mac = app.mac.read().clone();
    if stand_in && mac.real() {
        return Ok(());
    }
    let lack = match mac.access(t) {
        Access::Allowed => return Ok(()),
        // (whoever cannot ask says so where the device would be opened)
        _ if mac.can_ask(t).is_err() => return Ok(()),
        Access::NotAsked => Lack::NotAsked(t),
        Access::Refused => Lack::Refused(t),
        Access::Restricted => Lack::Restricted(t),
    };
    let say = match &lack {
        Lack::NotAsked(_) => format!("nobody has allowed {} yet: the person at this Mac is asked in the window of Pounce", t.en()),
        Lack::Restricted(_) => format!("{} is forbidden on this Mac by its administrator", t.en()),
        _ => format!("Pounce may not use {}: allow it in {}", t.en(), lack.page()),
    };
    app.activity.lacks(c, Want::of(&[], lack, say.clone(), None), true)?;
    // (another film was opened while the question stood: what was begun is not begun in it)
    bound::still_here(&app.engine.doc)?;
    if mac.access(t) == Access::Allowed { Ok(()) } else { Err(still(app, c, &say)) }
}
/// macOS has not been answered yet.
pub fn undecided(app: &App, lack: &Lack) -> bool {
    match lack {
        Lack::NotAsked(Thing::Speech) => pn_speech::recogniser().access() == Access::NotAsked,
        Lack::NotAsked(t) => app.mac.read().access(*t) == Access::NotAsked,
        _ => false,
    }
}
/// The permission for a device as the commands name it.
pub(crate) fn device_permission(app: &App, t: Thing, stand_in: bool) -> &'static str {
    let mac = app.mac.read().clone();
    match mac.access(t) {
        _ if stand_in && mac.real() => "granted",
        Access::Allowed => "granted",
        _ if mac.can_ask(t).is_err() => "not_the_app",
        Access::NotAsked => "undetermined",
        _ => "denied",
    }
}
/// macOS keeps it from Pounce: "operation not permitted". (What the rights of the file forbid is "permission denied".)
fn kept(mac: &dyn Mac, path: &Path) -> bool {
    mac.reads(path).is_err_and(|e| e.raw_os_error() == Some(1))
}
/// Files of a call that lie where macOS asks: where it has said no, the person is asked to change that.
pub(crate) fn files(app: &App, c: &Ctx, all: Vec<PathBuf>) -> Result<()> {
    let mac = app.mac.read().clone();
    let mut seen: Vec<Place> = vec![];
    for f in all {
        let Some(place) = mac.place(&f).filter(|p| !seen.contains(p)) else { continue };
        if !kept(&*mac, &f) {
            continue;
        }
        let lack = Lack::Files(place.clone());
        let say = format!("macOS keeps {} from Pounce ({}): allow it in {}", place.en(), f.display(), lack.page());
        let (m, p) = (mac.clone(), f.clone());
        let there = There(Arc::new(move || !kept(&*m, &p)));
        app.activity.lacks(c, Want::of(&[file_name(&f.to_string_lossy()).to_string()], lack, say.clone(), Some(there)), true)?;
        if kept(&*mac, &f) {
            return Err(still(app, c, &say));
        }
        seen.push(place)
    }
    Ok(())
}
/// The media of the project that has just been opened: what macOS keeps from Pounce is asked for in the window, once for each place. (Not on the thread of the window: macOS
/// may ask by itself when a file is opened, and nothing goes on until it has its answer.)
pub fn media(app: &App) {
    let mac = app.mac.read().clone();
    let p = app.project();
    let mut first: Vec<(Place, PathBuf, usize)> = vec![];
    for m in p.media.values() {
        let f = PathBuf::from(&m.path);
        let Some(place) = mac.place(&f) else { continue };
        match first.iter_mut().find(|x| x.0 == place) {
            Some(x) => x.2 += 1,
            None => first.push((place, f, 1)),
        }
    }
    for (place, f, n) in first.into_iter().filter(|x| kept(&*mac, &x.1)) {
        let lack = Lack::Files(place.clone());
        let say = format!("macOS keeps {} from Pounce, where {n} media of this project lie: allow it in {}", place.en(), lack.page());
        let what = if n == 1 { vec![file_name(&f.to_string_lossy()).to_string()] } else { vec![String::new(); n] };
        // (the question stands; there is nobody to tell)
        let _ = app.activity.lacks(&Ctx { actor: "person", ..Ctx::none() }, Want::of(&what, lack, say, None), false);
    }
}

// ------------------------------------------------------------------ speech
/// What stands in the way of listening in a language; Err: nothing that the person could be asked about.
fn lack(r: &dyn Recogniser, l: &Language) -> std::result::Result<Lack, String> {
    let s = r.state(l);
    match s {
        State::NotAsked => r.can_ask().map(|_| Lack::NotAsked(Thing::Speech)).map_err(|e| format!("speech recognition has not been allowed yet, and it cannot be asked for here: {e}")),
        State::Refused => Ok(Lack::Refused(Thing::Speech)),
        State::Restricted => Ok(Lack::Restricted(Thing::Speech)),
        State::NotInstalled => Ok(Lack::Language { missing: l.clone(), instead: here(r), unlike: None }),
        _ => Err(s.say(&l.en)),
    }
}
/// Languages that are on this Mac.
pub(crate) fn here(r: &dyn Recogniser) -> Vec<Language> {
    r.languages().into_iter().filter(|x| r.installed(x) == State::Ready).collect()
}
/// One of the languages can be listened to, or the person is asked for what is missing (of the first of them): for the permission, then for the language, each once.
pub(crate) fn listen(app: &App, c: &Ctx, r: &Arc<dyn Recogniser>, what: &[String], languages: &dyn Fn() -> Vec<Language>) -> Result<()> {
    let mut asked: Vec<String> = vec![];
    loop {
        let all = languages();
        let Some(first) = all.first().filter(|_| !all.iter().any(|l| r.state(l) == State::Ready)) else { return Ok(()) };
        let was = r.state(first);
        let say = was.say(&first.en);
        let lack = lack(&**r, first).map_err(|e| anyhow!("{e}"))?;
        // (macOS has asked, and the answer was no)
        if asked.contains(&lack.key()) {
            return Err(still(app, c, &say));
        }
        asked.push(lack.key());
        let (r2, l) = (r.clone(), first.clone());
        let there = There(Arc::new(move || !matches!(r2.state(&l), State::NotAsked | State::Refused | State::Restricted) && (was != State::NotInstalled || r2.state(&l) == State::Ready)));
        app.activity.lacks(c, Want::of(what, lack, say, Some(there)), true)?
    }
}
/// A recording is in none of the languages of this Mac, but probably in `missing`: the person is asked for it. Ok: it is there now.
pub(crate) fn another(app: &App, c: &Ctx, r: &Arc<dyn Recogniser>, what: &str, missing: &Language, unlike: &Language) -> Result<()> {
    let instead = here(&**r);
    let ids = instead.iter().map(|l| l.id.clone()).collect::<Vec<_>>().join(" or ");
    let say = format!(
        "'{what}' does not sound like {}, and is probably in {} ({}), which is not on this Mac: add it in System Settings › Keyboard › Dictation › Languages. Nothing was written down; language={ids} does it all the same",
        unlike.en, missing.en, missing.id
    );
    let (r2, l) = (r.clone(), missing.clone());
    let there = There(Arc::new(move || r2.state(&l) == State::Ready));
    app.activity.lacks(c, Want::of(&[what.to_string()], Lack::Language { missing: missing.clone(), instead, unlike: Some(unlike.clone()) }, say.clone(), Some(there)), true)?;
    if r.state(missing) == State::Ready { Ok(()) } else { Err(still(app, c, &say)) }
}
/// The permission as `transcript op=languages` names it.
pub(crate) fn permission(r: &dyn Recogniser) -> &'static str {
    match r.access() {
        Access::NotAsked => "not_asked",
        Access::Refused => "refused",
        Access::Restricted => "restricted",
        Access::Allowed => "allowed",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn where_macos_asks() {
        let of = |p: &str| Place::within(Path::new("/Users/me"), Path::new(p));
        assert_eq!(of("/Users/me/Desktop/a.mov"), Some(Place::Desktop));
        assert_eq!(of("/Users/me/Documents"), Some(Place::Documents));
        assert_eq!(of("/Users/me/Downloads/x/y.wav"), Some(Place::Downloads));
        assert_eq!(of("/Users/me/Library/Mobile Documents/com~apple~CloudDocs/a.mov"), Some(Place::Cloud));
        assert_eq!(of("/Volumes/CARD/DCIM/1.mov"), Some(Place::Disk("CARD".into())));
        for p in ["/Users/me/Movies/a.mov", "/Users/me/DesktopX/a.mov", "/Users/you/Desktop/a.mov", "/Volumes", "/tmp/a"] {
            assert_eq!(of(p), None, "{p}");
        }
    }
    /// What Cargo starts asks this Mac for nothing and opens nothing of the person's.
    #[test]
    fn a_test_asks_for_nothing() {
        let m = ThisMac;
        for t in [Thing::Microphone, Thing::Camera, Thing::Screen] {
            assert!(m.can_ask(t).is_err() && m.access(t) != Access::Allowed, "{t:?}");
        }
        assert!(m.reads(Path::new("/nonexistent/of/nobody")).is_ok(), "a file was looked for");
    }
}
