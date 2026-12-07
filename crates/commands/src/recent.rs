//! Projects that were open on this Mac, newest first: the list of the start panel, the menus and `project op=recent`. Opening, making and saving
//! a project under a new name puts it in front; the pictures are made by the window (`views/src/posters.rs`).
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Most projects that are remembered.
pub const MOST: usize = 20;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub path: String,
    pub name: String,
    /// Seconds since 1970.
    pub at: u64,
    /// Name of its picture beside the list, "" = none yet.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub poster: String,
}
impl Recent {
    /// The file is not there any more, or its volume is not.
    pub fn missing(&self) -> bool {
        !Path::new(&self.path).is_file()
    }
    /// A frame of it, as a file.
    pub fn poster(&self) -> Option<PathBuf> {
        (!self.poster.is_empty()).then(|| posters().join(&self.poster))
    }
}
/// Where the pictures are.
pub fn posters() -> PathBuf {
    support_dir().join("Posters")
}
fn file() -> PathBuf {
    support_dir().join("Recent.json")
}
/// One writer at a time in this process. (Another process reads and writes the whole list within a millisecond; nothing but an entry can be lost.)
static WRITING: Mutex<()> = Mutex::new(());
fn read() -> Vec<Recent> {
    match std::fs::read(file()) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            logw!("recent", "cannot read {}: {e}", file().display());
            vec![]
        }),
        // it was one of the settings
        Err(_) => std::fs::read(support_dir().join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| serde_json::from_value(v["recent"].clone()).ok())
            .unwrap_or_default(),
    }
}
/// The list as this process knows it.
#[derive(Default)]
pub struct Recents {
    list: Mutex<Option<Arc<Vec<Recent>>>>,
    /// Paths where there was no file at the last look.
    gone: Mutex<HashSet<String>>,
}
impl Recents {
    pub fn list(&self) -> Arc<Vec<Recent>> {
        if let Some(v) = &*self.list.lock() {
            return v.clone();
        }
        // from the settings of an older version it goes into its own file, before they are written again without it
        self.change(|_| {});
        self.list.lock().get_or_insert_with(|| Arc::new(read())).clone()
    }
    /// What other processes did to it, and which files are there; true when something is new. Not for the thread of the interface: a volume may
    /// sleep.
    pub fn refresh(&self) -> bool {
        let now = read();
        let gone: HashSet<String> = now.iter().filter(|r| r.missing()).map(|r| r.path.clone()).collect();
        let other = std::mem::replace(&mut *self.gone.lock(), gone.clone()) != gone;
        let mut g = self.list.lock();
        let new = g.as_ref().is_none_or(|v| **v != now);
        if new {
            *g = Some(Arc::new(now))
        }
        new || other
    }
    /// There was no file at the last look.
    pub fn gone(&self, path: &str) -> bool {
        self.gone.lock().contains(path)
    }
    fn change(&self, f: impl FnOnce(&mut Vec<Recent>)) {
        let _one = WRITING.lock();
        let old = read();
        let mut v = old.clone();
        f(&mut v);
        v.truncate(MOST);
        if v != old || !file().exists() && !v.is_empty() {
            let bytes = serde_json::to_vec_pretty(&v).unwrap_or_default();
            if let Err(e) = write_atomic(&file(), &bytes) {
                logw!("recent", "{}: {e:#}", file().display());
            }
            // pictures of what is not in the list any more
            for o in old.iter().filter(|o| !o.poster.is_empty() && !v.iter().any(|x| x.poster == o.poster)) {
                let _ = std::fs::remove_file(posters().join(&o.poster));
            }
        }
        *self.list.lock() = Some(Arc::new(v));
    }
    /// The project is open here now. `""`: one without a file, which is not in the list.
    pub fn opened(&self, path: &str, name: &str) {
        if path.is_empty() {
            return;
        }
        let at = versions::unix_now();
        self.gone.lock().remove(path);
        // said twice (by the command and by the window)
        if file().exists() && read().first().is_some_and(|r| r.path == path && r.name == name && r.at.abs_diff(at) < 3) {
            return;
        }
        self.change(|v| {
            let was = v.iter().position(|r| r.path == path).map(|i| v.remove(i));
            let poster = was.map(|r| r.poster).unwrap_or_default();
            v.insert(0, Recent { path: path.into(), name: name.into(), at, poster });
        });
    }
    /// Not in the list any more; the project stays where it is. False: it was not there.
    pub fn forget(&self, path: &str) -> bool {
        let mut had = false;
        self.change(|v| v.retain(|r| {
            had |= r.path == path;
            r.path != path
        }));
        had
    }
    /// The project has another place and another name.
    pub fn moved(&self, from: &str, to: &str) {
        if self.list().iter().any(|r| r.path == from) {
            self.change(|v| {
                v.retain(|r| r.path != to);
                for r in v.iter_mut().filter(|r| r.path == from) {
                    if r.name == file_stem(from) {
                        r.name = file_stem(to).into()
                    }
                    r.path = to.into();
                }
            });
        }
    }
    /// None is kept of it (it was locked).
    pub(crate) fn no_picture(&self, path: &str) {
        self.change(|v| v.iter_mut().filter(|r| r.path == path).for_each(|r| r.poster.clear()))
    }
    /// A picture of the project, as JPEG.
    pub fn picture(&self, path: &str, jpeg: &[u8]) -> Result<()> {
        if !self.list().iter().any(|r| r.path == path) {
            return Ok(());
        }
        let name = format!("{:016x}-{:x}.jpg", hash64(path.as_bytes(), 0), hash64(jpeg, 0) as u32);
        std::fs::create_dir_all(posters())?;
        write_atomic(&posters().join(&name), jpeg)?;
        self.change(|v| {
            if let Some(r) = v.iter_mut().find(|r| r.path == path) {
                r.poster = name
            }
        });
        Ok(())
    }
}
/// What a project file shows of itself, without opening it: its active timeline (else the first one with something on it), where it was left, or a third
/// into it when nobody was there yet.
pub fn shown(path: &Path) -> Result<(ProjectRef, SequenceRef, Time)> {
    let p = Arc::new(pn_model::serialize::load_project(path)?);
    let some = |s: &&SequenceRef| s.duration() > Time::ZERO;
    let s = p.active().filter(some).or_else(|| p.sequences.values().find(some)).cloned().with_context(|| format!("{} has nothing on a timeline", path.display()))?;
    let left = std::fs::read(crate::versions::home(&p).join("view.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| serde_json::from_value::<Time>(v["playhead"].clone()).ok());
    let t = left.filter(|t| (Time::ZERO..s.duration()).contains(t)).unwrap_or(s.duration() / 3);
    Ok((p.clone(), s.clone(), s.rate.snap_down(t)))
}
/// `project op=recent`.
pub(crate) fn answer(app: &App) -> Value {
    app.recent.list();
    app.recent.refresh();
    let open = app.project().path.clone();
    let v: Vec<Value> = app
        .recent
        .list()
        .iter()
        .map(|r| {
            let mut o = json!({"path": r.path, "name": r.name, "opened_unix": r.at, "missing": r.missing()});
            if let Some(p) = r.poster().filter(|p| p.is_file()) {
                o["poster"] = json!(p)
            }
            if r.path == open {
                o["open"] = true.into()
            }
            o
        })
        .collect();
    json!({"recent": v})
}
