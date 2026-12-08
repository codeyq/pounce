//! Libraries of other makers for video cards: the outputs (`video_out`) and the inputs (`card`) of them. Each lies in a folder of the library, is run after the person has allowed exactly
//! that file, as it was then, and runs in a helper process. A file that is another one now is asked about again. There is no other way to run one.
use crate::ofx::link::Link;
use crate::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

/// What says to the helper (`ofx::host::run`) which of them it hosts, and no effect.
pub(crate) const HOSTS: &str = "POUNCE_HOSTS";
const EXT: &str = ".dylib";
const ALLOWED: &str = "Allowed.json";
/// What is looked at of what a plug-in may load.
const MOST_FILES: usize = 10_000;
const MOST_BYTES: u64 = 1 << 30;

/// A library in the folder.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plugin {
    /// The name of its file.
    pub file: String,
    /// The person has allowed exactly this file.
    pub allowed: bool,
    /// Why it cannot be.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    #[serde(skip)]
    mark: String,
}
/// The name of one, by that of its file.
pub fn name(file: &str) -> &str {
    file.trim_end_matches(EXT)
}
/// One kind of them.
pub struct Kind {
    /// Its folder of the library.
    folder: &'static str,
    /// What the helper is told (`HOSTS`).
    hosts: &'static str,
}
pub const OUTPUTS: Kind = Kind { folder: "Video Outputs", hosts: "video_out" };
pub const INPUTS: Kind = Kind { folder: "Capture Cards", hosts: "card" };
/// A process that was started to host one of them does so. None: it was not.
pub(crate) fn hosted() -> Option<Result<()>> {
    let what = std::env::var(HOSTS).ok()?;
    if what == OUTPUTS.hosts {
        return Some(crate::video_out::host::run());
    }
    (what == INPUTS.hosts).then(crate::card::host::run)
}
/// The side of the helper: answers until the other side is gone.
pub(crate) fn serve(mut answer: impl FnMut(&Value, Vec<std::os::fd::OwnedFd>) -> Result<Value>) -> Result<()> {
    let mut s = crate::ofx::host::socket()?;
    while let Ok((a, fds)) = crate::ofx::wire::receive(&mut s) {
        let o = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(&a, fds))) {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => json!({"error": format!("{e:#}")}),
            Err(_) => json!({"error": "the helper failed"}),
        };
        if crate::ofx::wire::send(&mut s, &o, &[]).is_err() {
            break;
        }
    }
    Ok(())
}
impl Kind {
    pub fn folder(&self) -> PathBuf {
        support_path().join(self.folder)
    }
    fn allowed(&self) -> BTreeMap<String, String> {
        std::fs::read(self.folder().join(ALLOWED)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    /// The mark of all that a plug-in of the folder can load: whatever lies in it, and, of what is a link there, whatever lies where that leads: a program looks for its parts beside the file
    /// that it is. (A plug-in loads what it likes of it, so that what was allowed is all of it. One that comes beside another: both are allowed anew.) What cannot be looked at cannot be allowed: why.
    fn beside(&self) -> std::result::Result<String, String> {
        let root = self.folder();
        let shown = |p: &std::path::Path| with_tilde(&p.to_string_lossy());
        let (mut todo, mut seen, mut all, mut left) = (vec![root.clone()], std::collections::HashSet::new(), vec![], MOST_BYTES);
        while let Some(d) = todo.pop() {
            // (a folder that several ways lead to is looked at once)
            let real = std::fs::canonicalize(&d).map_err(|e| format!("{} cannot be read: {e}", shown(&d)))?;
            if !seen.insert(real) {
                continue;
            }
            for e in std::fs::read_dir(&d).map_err(|e| format!("the folder {} cannot be read: {e}", shown(&d)))? {
                let e = e.map_err(|e| format!("the folder {} cannot be read: {e}", shown(&d)))?;
                let (p, name) = (e.path(), e.file_name());
                if d == root && name == ALLOWED || name == ".DS_Store" {
                    continue;
                }
                if all.len() >= MOST_FILES {
                    return Err(format!("there are more than {MOST_FILES} files in {}, or where its links lead: put the plug-in itself into the folder, with what it needs", shown(&root)));
                }
                let m = std::fs::symlink_metadata(&p).map_err(|e| format!("{} cannot be read: {e}", shown(&p)))?;
                // (a link by where it leads, and by what lies there)
                let to = if m.is_symlink() { std::fs::read_link(&p).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default() } else { String::new() };
                let there = match std::fs::metadata(&p) {
                    Ok(t) => t,
                    Err(_) if m.is_symlink() => {
                        all.push(format!("{} {to} nothing", p.display()));
                        continue;
                    }
                    Err(e) => return Err(format!("{} cannot be read: {e}", shown(&p))),
                };
                if there.is_dir() {
                    all.push(format!("{} {to} folder", p.display()));
                    todo.push(p);
                    continue;
                }
                if !there.is_file() {
                    return Err(format!("{} is no file", shown(&p)));
                }
                if m.is_symlink() {
                    let real = std::fs::canonicalize(&p).map_err(|e| format!("{} cannot be read: {e}", shown(&p)))?;
                    todo.extend(real.parent().map(PathBuf::from))
                }
                let b = bounded::read(&p, left).map_err(|e| if there.len() > left { format!("there is more than a gigabyte in {}, or where its links lead", shown(&root)) } else { format!("{} cannot be read: {e}", shown(&p)) })?;
                left = left.saturating_sub(b.len() as u64);
                all.push(format!("{} {to} {}", p.display(), plain::mark(&b)))
            }
        }
        all.sort();
        Ok(plain::mark(all.join("\n").as_bytes()))
    }
    /// The libraries of the folder, by name. None is run.
    pub fn plugins(&self) -> Vec<Plugin> {
        // (a folder that is not there has none)
        let Ok(dir) = std::fs::read_dir(self.folder()) else { return vec![] };
        let (ok, beside) = (self.allowed(), self.beside());
        let mut v: Vec<Plugin> = dir.flatten().filter_map(|e| {
            let file = e.file_name().to_str().filter(|n| n.ends_with(EXT) && !n.starts_with('.'))?.to_string();
            let own = plain::mark(&bounded::read(&e.path(), 256 << 20).ok()?);
            Some(match &beside {
                Ok(b) => {
                    let mark = plain::mark(format!("{own} {b}").as_bytes());
                    Plugin { allowed: ok.get(&file) == Some(&mark), file, mark, why: String::new() }
                }
                Err(why) => Plugin { allowed: false, file, mark: String::new(), why: why.clone() },
            })
        }).collect();
        v.sort_by(|a, b| a.file.cmp(&b.file));
        v
    }
    fn plugin(&self, file: &str) -> Result<Plugin> {
        self.plugins().into_iter().find(|p| p.file == file || name(&p.file) == file).with_context(|| format!("there is no plug-in '{file}' in {}", with_tilde(&self.folder().to_string_lossy())))
    }
    /// The person says that this file, as it is now, may be run or may not. One that cannot be allowed is not, and says why.
    pub fn allow(&self, file: &str, yes: bool) -> Result<Plugin> {
        let mut p = self.plugin(file)?;
        let yes = yes && p.why.is_empty();
        let mut a = self.allowed();
        if yes { a.insert(p.file.clone(), p.mark.clone()) } else { a.remove(&p.file) };
        write_atomic(&self.folder().join(ALLOWED), &serde_json::to_vec_pretty(&a)?)?;
        p.allowed = yes;
        Ok(p)
    }
    /// Runs one in a helper of its own: the way to it, and what it said when it was loaded.
    pub(crate) fn start(&self, file: &str, wait: Duration) -> Result<(Link, Value)> {
        // (looked at now: the file that was allowed, and not another one that lies there)
        let p = self.plugin(file)?;
        ensure!(p.allowed, "the plug-in {} was not allowed yet, or is another file now: the person at this Mac allows it in the settings", p.file);
        let mut c = crate::ofx::helper().context("plug-ins of video cards need the helper program of Pounce")?;
        c.env(HOSTS, self.hosts);
        let mut l = Link::of(c)?;
        let o = l.ask(&json!({"op": "load", "path": self.folder().join(&p.file)}), &[], wait)?;
        Ok((l, o))
    }
}
