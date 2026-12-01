//! Looking through folders: what is found, and what could not be looked into. A folder that cannot be read, an entry that has no facts, a link
//! that points nowhere or a limit that is reached is told to whoever asked; nothing is left out without a word (E-3).
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A file that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    /// Path below the folder where the walk began.
    pub rel: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    /// What the file is, whatever its name: two names of one file are one file.
    pub id: (u64, u64),
}
/// (path, why): not looked into, so whatever is there is missing from the result.
pub type Missed = (String, String);

#[derive(Copy, Clone, Debug)]
pub struct Limits {
    pub depth: u32,
    pub files: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Limits { depth: 64, files: 1_000_000 }
    }
}
#[derive(Debug, Default)]
pub struct Walk {
    pub found: Vec<Found>,
    pub missed: Vec<Missed>,
    /// Folders that were entered: a link back to one of them is not followed again.
    seen: HashSet<(u64, u64)>,
}
fn told(p: &Path, why: impl Into<String>) -> Missed {
    (p.to_string_lossy().into_owned(), why.into())
}
/// Errors as people read them.
pub fn why(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "permission denied".into(),
        std::io::ErrorKind::NotFound => "it is not there".into(),
        _ => e.to_string(),
    }
}
/// Everything below `root` in the order of names. Hidden files and folders are left to the system that made them. `enter` says which folders
/// to look into; `cancelled` ends the walk early.
pub fn walk(root: &Path, limits: Limits, enter: &dyn Fn(&Path) -> bool, cancelled: &dyn Fn() -> bool) -> Walk {
    let mut w = Walk::default();
    w.look(root, limits, enter, cancelled);
    w
}
impl Walk {
    /// Looks through one more folder; what was entered before is not entered again.
    pub fn look(&mut self, root: &Path, limits: Limits, enter: &dyn Fn(&Path) -> bool, cancelled: &dyn Fn() -> bool) {
        self.folder(root, &mut PathBuf::new(), 0, limits, enter, cancelled);
    }
    fn folder(&mut self, d: &Path, rel: &mut PathBuf, depth: u32, l: Limits, enter: &dyn Fn(&Path) -> bool, cancelled: &dyn Fn() -> bool) {
        if cancelled() {
            return;
        }
        match std::fs::metadata(d) {
            Ok(m) if !self.seen.insert((m.dev(), m.ino())) => return,
            Ok(_) => {}
            Err(e) => return self.missed.push(told(d, why(&e))),
        }
        if depth > l.depth {
            return self.missed.push(told(d, format!("folders are nested more than {} deep", l.depth)));
        }
        let rd = match std::fs::read_dir(d) {
            Ok(r) => r,
            Err(e) => return self.missed.push(told(d, why(&e))),
        };
        let mut names = vec![];
        for e in rd {
            match e {
                Ok(e) => names.push(e.file_name()),
                // the rest of this folder is unknown
                Err(e) => self.missed.push(told(d, format!("it could not be read to the end: {}", why(&e)))),
            }
        }
        names.sort();
        for n in names {
            if n.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = d.join(&n);
            // links are followed
            let m = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(e) => {
                    let link = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
                    let text = if link { format!("the link leads nowhere: {}", why(&e)) } else { why(&e) };
                    self.missed.push(told(&path, text));
                    continue;
                }
            };
            rel.push(&n);
            if m.is_dir() {
                if enter(&path) {
                    self.folder(&path, rel, depth + 1, l, enter, cancelled);
                }
            } else if m.is_file() {
                if self.found.len() >= l.files {
                    self.missed.push(told(d, format!("there are more than {} files", l.files)));
                    rel.pop();
                    return;
                }
                let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                self.found.push(Found { path, rel: rel.clone(), size: m.len(), modified, id: (m.dev(), m.ino()) });
            }
            // sockets, pipes and devices are not files that could be kept
            rel.pop();
        }
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pounce-{name}-{}", std::process::id()));
        // a folder that a test closed opens again
        fn open(d: &Path) {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o755));
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    open(&e.path())
                }
            }
        }
        if d.exists() {
            open(&d);
        }
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    pub fn close(p: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    fn all(d: &Path, l: Limits) -> (Vec<String>, Vec<Missed>) {
        let w = walk(d, l, &|_| true, &|| false);
        (w.found.iter().map(|f| f.rel.to_string_lossy().into_owned()).collect(), w.missed)
    }
    #[test]
    fn tells_what_it_could_not_read() {
        let d = tmp("walk-closed");
        for f in ["DCIM/100/A.MOV", "DCIM/101/B.MOV", "DCIM/102/C.MOV"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), b"x").unwrap();
        }
        close(&d.join("DCIM/101"));
        std::os::unix::fs::symlink(d.join("nowhere"), d.join("DCIM/100/D.MOV")).unwrap();
        let (f, m) = all(&d, Limits::default());
        assert_eq!(f, ["DCIM/100/A.MOV", "DCIM/102/C.MOV"]);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[0].0.ends_with("D.MOV") && m[0].1.contains("nowhere"), "{m:?}");
        assert!(m[1].0.ends_with("DCIM/101") && m[1].1 == "permission denied", "{m:?}");
        // a folder that is not there
        let (f, m) = all(&d.join("gone"), Limits::default());
        assert_eq!((f.len(), m.len()), (0, 1));
    }
    #[test]
    fn circles_are_walked_once() {
        let d = tmp("walk-circle");
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/x.mov"), b"x").unwrap();
        std::os::unix::fs::symlink(&d, d.join("a/b/up")).unwrap();
        std::os::unix::fs::symlink(d.join("a"), d.join("a/again")).unwrap();
        // a link to a folder elsewhere is content like any other
        let other = tmp("walk-other");
        std::fs::write(other.join("y.mov"), b"y").unwrap();
        std::os::unix::fs::symlink(&other, d.join("linked")).unwrap();
        let (f, m) = all(&d, Limits::default());
        assert_eq!((f, m), (vec!["a/b/x.mov".to_string(), "linked/y.mov".into()], vec![]));
    }
    #[test]
    fn limits_are_told() {
        let d = tmp("walk-limits");
        std::fs::create_dir_all(d.join("a/b/c")).unwrap();
        for i in 0..5 {
            std::fs::write(d.join(format!("{i}.mov")), b"x").unwrap();
        }
        std::fs::write(d.join("a/b/c/deep.mov"), b"x").unwrap();
        let (f, m) = all(&d, Limits { depth: 2, files: 100 });
        assert_eq!((f.len(), m.len()), (5, 1));
        assert!(m[0].0.ends_with("a/b/c"), "{m:?}");
        let (f, m) = all(&d, Limits { depth: 64, files: 3 });
        assert_eq!((f.len(), m.len()), (3, 1), "{m:?}");
    }
}
