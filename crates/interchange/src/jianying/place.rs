//! Where a draft says that its files lie, and which of them may be followed: those in its own folder, and in folders that somebody named.
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

/// Folders that are told, at most.
const MOST: usize = 64;

/// The last part of a path, of this system or of another.
pub(super) fn name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or("")
}
#[derive(Debug, Default)]
pub(crate) struct Places {
    /// The folder of the draft, as it was named.
    base: Option<PathBuf>,
    /// It and the folders that may be followed, as they were named and as they really are.
    open: Vec<PathBuf>,
    /// Folders that files are said to lie in and that were not looked into.
    pub outside: BTreeSet<String>,
    pub files: usize,
}
/// Without "." and "..": nothing is looked at.
fn tidy(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => out.pop().then_some(())?,
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    Some(out)
}
impl Places {
    pub fn new(base: Option<&Path>, roots: &[PathBuf]) -> Places {
        let base = base.filter(|b| b.is_absolute()).map(Path::to_path_buf);
        let named = base.iter().chain(roots).filter(|r| r.is_absolute() && r.components().count() > 1);
        let open = named.flat_map(|r| [tidy(r), std::fs::canonicalize(r).ok()]).flatten().collect();
        Places { base, open, ..Default::default() }
    }
    /// Where a file lies that may be followed ("" = nowhere that may), and what it is called.
    pub fn link(&mut self, said: &str) -> (String, String) {
        let said = said.trim().replace('\\', "/");
        let called = name(&said).to_string();
        if called.is_empty() || said.contains('\0') {
            return Default::default();
        }
        // the folder of the draft itself: ##_draftpath_placeholder_<id>_##/materials/a.mp4
        let own = said.strip_prefix("##_draftpath_placeholder_").and_then(|r| r.split_once("_##")).map(|r| r.1.trim_start_matches('/'));
        let drive = said.as_bytes().get(1) == Some(&b':');
        let at = match (own, &self.base) {
            (Some(rest), Some(b)) => b.join(rest),
            (None, _) if said.starts_with('/') => PathBuf::from(&said),
            // (what counts from the folder of the draft; a disk of Windows is not here)
            (None, Some(b)) if !drive && !said.starts_with('#') => b.join(&said),
            _ => return (String::new(), called),
        };
        let Some(at) = tidy(&at) else { return (String::new(), called) };
        if !self.open.iter().any(|o| at.starts_with(o)) {
            self.files += 1;
            if let Some(d) = at.parent().filter(|d| d.components().count() > 1 && self.outside.len() < MOST) {
                self.outside.insert(d.to_string_lossy().into_owned());
            }
            return (String::new(), called);
        }
        // a link inside of it may lead out of it
        match std::fs::canonicalize(&at) {
            Ok(real) if real.is_file() && self.open.iter().any(|o| real.starts_with(o)) => (at.to_string_lossy().into_owned(), called),
            _ => (String::new(), called),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_inside() {
        let d = std::env::temp_dir().join(format!("pounce-draft-places-{}", std::process::id()));
        let (a, b) = (d.join("draft"), d.join("other"));
        std::fs::create_dir_all(a.join("materials")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("materials/in.mp4"), "x").unwrap();
        std::fs::write(b.join("out.mp4"), "x").unwrap();
        std::os::unix::fs::symlink(b.join("out.mp4"), a.join("materials/link.mp4")).unwrap();
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let place = "##_draftpath_placeholder_0E685133-18CE-45ED-8CB8-2904A212EC80_##";
        let mut p = Places::new(Some(&a), &[]);
        let found = s(&a.join("materials/in.mp4"));
        for said in [found.clone(), format!("{place}/materials/in.mp4"), "materials\\in.mp4".into(), s(&a.join("materials/../materials/./in.mp4"))] {
            assert_eq!(p.link(&said), (found.clone(), "in.mp4".into()), "{said}");
        }
        assert!(p.outside.is_empty());
        // out of it: by its path, by going up, by a link
        for said in [s(&b.join("out.mp4")), format!("{place}/../other/out.mp4"), "../other/out.mp4".into()] {
            assert_eq!(p.link(&said), (String::new(), "out.mp4".into()), "{said}");
        }
        assert_eq!(p.outside.iter().cloned().collect::<Vec<_>>(), [s(&b)]);
        assert_eq!(p.files, 3);
        assert_eq!(p.link(&s(&a.join("materials/link.mp4"))).0, "");
        // what is not here
        for said in ["D:\\Footage\\a.mp4", "C:/x/a.mp4", &format!("{place}/materials/a.mp4")] {
            assert_eq!(p.link(said), (String::new(), "a.mp4".into()), "{said}");
        }
        assert_eq!((p.link(""), p.link("a\0b").0), (Default::default(), String::new()));
        assert_eq!(p.outside.len(), 1);
        // with a word for the other folder
        let mut p = Places::new(Some(&a), std::slice::from_ref(&b));
        assert_eq!(p.link(&s(&b.join("out.mp4"))).0, s(&b.join("out.mp4")));
        assert!(p.outside.is_empty());
        // the whole disk is no folder
        assert_eq!(Places::new(None, &[PathBuf::from("/")]).link("/etc/hosts").0, "");
        for f in ["draft/materials/in.mp4", "draft/materials/link.mp4", "other/out.mp4"] {
            std::fs::remove_file(d.join(f)).unwrap();
        }
        for f in ["draft/materials", "draft", "other", ""] {
            std::fs::remove_dir(d.join(f)).unwrap();
        }
    }
}
