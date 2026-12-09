//! **An archive is a folder that people go on working in**: what they put into it, and what they save there, is not in its list of contents, and is the archive's all the same. Whoever looks through it names
//! it, and whoever restores it takes it along: what is lost there is lost, for the original may be wiped long since.
use super::needs;
use super::package::{Item, Kind, LeftOut, MANIFEST, Manifest, Watch};
use crate::recording::alike;
use pn_base::*;
use pn_model::places::{Place, list, there};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// What lies in the folder of an archive and is not in its list.
#[derive(Default)]
pub(super) struct Added {
    /// By its name below the folder, with how large it is.
    pub files: Vec<(String, u64)>,
    /// Links to something in the folder: the name, and where it leads.
    links: Vec<(String, PathBuf)>,
    /// Links to another place.
    pub away: Vec<String>,
    /// What cannot be taken along, and why.
    pub left: Vec<LeftOut>,
}
/// States of a film that Pounce keeps beside it (`pn_model::saves`). Whatever else is hidden is of the system, or of who has the film open.
fn states(name: &str) -> bool {
    name.ends_with(".saves") || name.ends_with(".backups")
}
impl Added {
    pub fn of(dir: &Path, m: &Manifest) -> Added {
        let mut out = Added::default();
        let known: HashSet<String> = m.files.iter().map(|f| alike(&f.path)).chain([alike(MANIFEST)]).collect();
        out.look(dir, "", &known, 0);
        out
    }
    fn look(&mut self, dir: &Path, rel: &str, known: &HashSet<String>, deep: usize) {
        let mut cannot = |what: &str, why: String| self.left.push(LeftOut { what: what.into(), why });
        let all = match std::fs::read_dir(dir) {
            Ok(d) if deep < 64 => d,
            Ok(_) => return cannot(rel, "folders lie too deep in each other there".into()),
            Err(e) => return cannot(rel, crate::walk::why(&e)),
        };
        let mut all: Vec<_> = all.flatten().collect();
        all.sort_by_key(|e| e.file_name());
        for e in all {
            let Some(name) = e.file_name().to_str().map(str::to_string) else {
                self.left.push(LeftOut { what: e.file_name().to_string_lossy().into_owned(), why: "its name cannot be read".into() });
                continue;
            };
            let Ok(t) = e.file_type() else { continue };
            if name.starts_with('.') && !(t.is_dir() && states(&name)) {
                continue;
            }
            let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if t.is_dir() {
                self.look(&e.path(), &rel, known, deep + 1)
            } else if known.contains(&alike(&rel)) {
                continue;
            } else if t.is_symlink() {
                match std::fs::read_link(e.path()).ok().filter(|to| inside(&rel, to)) {
                    Some(to) => self.links.push((rel, to)),
                    None => self.away.push(rel),
                }
            } else if t.is_file() {
                self.files.push((rel, e.metadata().map_or(0, |m| m.len())))
            }
        }
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.1).sum()
    }
    /// The names of what people put there.
    pub fn names(&self) -> Vec<String> {
        self.files.iter().map(|f| f.0.clone()).filter(|f| !f.split('/').any(|n| n.starts_with('.'))).collect()
    }
    /// All of it goes along to `to`: each copy is read back. What did, with its checksum.
    pub fn take(&mut self, dir: &Path, to: &Path, buf: &mut [u8], w: &Watch, step: &mut dyn FnMut(u64, &str)) -> Result<Vec<(String, u64, String)>> {
        let mut out = vec![];
        for (rel, _) in &self.files {
            w.go()?;
            let (from, at) = (dir.join(rel), to.join(rel));
            // (a disk may tell names apart that another one does not)
            if std::fs::symlink_metadata(&at).is_ok() {
                self.left.push(LeftOut { what: rel.clone(), why: "something else has this name there".into() });
                continue;
            }
            let mut put = || -> Result<(u64, String)> {
                let x = std::fs::symlink_metadata(&from).map_err(|e| anyhow!("{}", crate::walk::why(&e)))?;
                pn_base::ground::folder(at.parent().context("no folder")?)?;
                let sum = super::folder::copy_file(&from, &at, (x.len(), x.modified()?), true, buf, w, &mut |n| step(n, file_name(rel)))?;
                if rel.ends_with(".pounce") {
                    pn_model::older::note_along(&from, &at)
                }
                Ok((x.len(), sum))
            };
            match put() {
                Ok((size, sum)) => out.push((rel.clone(), size, sum)),
                Err(e) => {
                    w.go()?;
                    // (a full disk is no reason to leave out what somebody made)
                    super::package::room(to, 0)?;
                    self.left.push(LeftOut { what: rel.clone(), why: format!("{e:#}") })
                }
            }
        }
        for (rel, leads) in &self.links {
            let at = to.join(rel);
            let put = || pn_base::ground::folder(at.parent().unwrap_or(to)).and_then(|_| std::os::unix::fs::symlink(leads, &at));
            if let Err(e) = put() {
                self.left.push(LeftOut { what: rel.clone(), why: e.to_string() })
            }
        }
        self.left.extend(self.away.iter().map(|f| LeftOut { what: f.clone(), why: "it is a link to another place".into() }));
        Ok(out)
    }
}
/// A link at `rel` leads to something in the same folder.
fn inside(rel: &str, to: &Path) -> bool {
    let mut deep = rel.matches('/').count() as i32;
    to.components().all(|c| {
        deep += match c {
            std::path::Component::Normal(_) => 1,
            std::path::Component::ParentDir => -1,
            std::path::Component::CurDir => 0,
            _ => return false,
        };
        deep >= 0
    })
}
/// What a film that lies in a folder uses, seen from there.
#[derive(Default)]
pub(super) struct Uses {
    /// Below the folder, each with the items of the pool that it is of.
    pub own: BTreeMap<String, Vec<Id>>,
    /// Elsewhere on this Mac: where.
    pub elsewhere: Vec<String>,
    /// Below the folder, where nothing lies: the name of the item or of the file, and where it is looked for.
    pub missing: Vec<(String, String)>,
}
impl Uses {
    pub fn of(p: &Project, dir: &Path) -> Uses {
        let real = |f: &Path| f.canonicalize().unwrap_or_else(|_| f.into());
        let home = real(dir);
        let below = |f: &Path| f.strip_prefix(dir).ok().map(PathBuf::from).or_else(|| real(f).strip_prefix(&home).ok().map(PathBuf::from)).map(|r| r.to_string_lossy().into_owned());
        let mut out = Uses::default();
        for f in needs::all_files(p) {
            if let Some(r) = below(&f) {
                out.own.entry(r).or_default();
            }
        }
        for m in p.media.values() {
            for r in needs::recording(m, false).files.iter().filter_map(|f| below(&f.0)) {
                out.own.entry(r).or_default().push(m.id)
            }
        }
        let mut far = BTreeSet::new();
        let media = p.media.values().map(|m| (m.lies_there(), m.name.as_str(), m.path.as_str()));
        let named = list(p).into_keys().filter(|x| x.0.read() && !matches!(x.0, Place::Media | Place::Proxy)).collect::<Vec<_>>();
        for (lies, name, f) in media.chain(named.iter().map(|(k, s)| (there(*k, s), file_name(s), s.as_str()))) {
            match (below(Path::new(f)), lies) {
                (None, true) => _ = far.insert(f.to_string()),
                (Some(r), false) => out.missing.push((name.into(), r)),
                _ => {}
            }
        }
        out.elsewhere = far.into_iter().collect();
        out
    }
    /// What of the files that were added is the film's, as the list of an archive has it.
    pub fn listed(&self, added: &[(String, u64, String)]) -> Vec<Item> {
        let of = |f: &&(String, u64, String)| self.own.contains_key(&f.0) && !f.0.ends_with(".pounce");
        added.iter().filter(of).map(|(path, size, sum)| Item { path: path.clone(), kind: if self.own[path].is_empty() { Kind::Sidecar } else { Kind::Media }, size: *size, xxh64: sum.clone(), media: self.own[path].clone(), ..Default::default() }).collect()
    }
}
/// What is said of what a film uses and does not have with it.
pub(super) fn elsewhere(f: &str) -> LeftOut {
    LeftOut { what: file_name(f).into(), why: format!("the project uses it where it lies, {f}: it is not in this folder") }
}
