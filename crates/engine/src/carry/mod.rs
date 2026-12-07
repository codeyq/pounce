//! Projects that travel: what a project needs from outside, folders and single files that hold it, bringing it back. Nothing is written over,
//! every copy is read back and compared, names of people and folders of this Mac stay at home.
pub mod along;
pub mod bwf;
pub mod folder;
pub mod fonts;
pub mod looked;
pub mod needs;
pub mod package;
pub mod tied;
pub mod transcode;
pub mod trim;
pub mod zip;

pub use needs::{MediaUse, Needs, needs};

use pn_base::*;
use crate::recording::Taken;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// Names that are free in a folder, also where the file system does not tell "A" from "a".
#[derive(Default)]
pub struct Names {
    taken: HashMap<String, Taken>,
}
impl Names {
    /// "dir/name", numbered when it is taken.
    pub fn give(&mut self, dir: &str, name: &str) -> String {
        let name = clean(name);
        let t = self.taken.entry(dir.to_lowercase()).or_default();
        let mut n = 1;
        loop {
            let f = if n == 1 { name.clone() } else { output::numbered(Path::new(&name), n).to_string_lossy().into_owned() };
            // the same letter in two spellings is one name on every file system of this system
            if t.insert(&f) {
                return in_dir(dir, &f);
            }
            n += 1;
        }
    }
    /// A recording (the first name) and what lies beside it, under one number: what is there of another one is never beside it.
    pub fn give_together(&mut self, dir: &str, names: &[String]) -> Vec<String> {
        let names: Vec<String> = names.iter().map(|n| clean(n)).collect();
        self.taken.entry(dir.to_lowercase()).or_default().together(&names).iter().map(|f| in_dir(dir, f)).collect()
    }
}
fn in_dir(dir: &str, f: &str) -> String {
    if dir.is_empty() { f.to_string() } else { format!("{dir}/{f}") }
}
/// A name that every file system takes.
pub fn clean(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_start_matches('.').trim_end_matches('.').trim();
    let end = (0..=s.len().min(180)).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
    if end == 0 { "Untitled".into() } else { s[..end].into() }
}
/// A name inside a package or an archive: below it, whatever it says.
pub fn inside(root: &Path, rel: &str) -> Result<PathBuf> {
    let p = Path::new(rel);
    let plain = !rel.is_empty() && !rel.contains('\\') && !rel.contains('\0') && p.components().all(|c| matches!(c, Component::Normal(_)));
    ensure!(plain, "'{rel}' is not a name inside the package");
    Ok(root.join(p))
}
/// All files of a media item are where it says.
pub fn files_exist(m: &pn_model::MediaItem) -> bool {
    if m.info.container == "image_sequence" {
        return pn_media::files_of(Path::new(&m.path), &m.source()).is_ok();
    }
    Path::new(&m.path).exists()
}
/// The folder is there and empty, or can be made.
pub fn fresh_folder(dir: &Path) -> Result<()> {
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => bail!("{}: {}", dir.display(), crate::walk::why(&e)),
        Ok(m) => {
            ensure!(std::fs::metadata(dir).is_ok_and(|m| m.is_dir()) || m.is_dir(), "{} is a file; choose a folder", dir.display());
            let rd = std::fs::read_dir(dir).map_err(|e| anyhow!("{}: {}", dir.display(), crate::walk::why(&e)))?;
            for e in rd {
                let e = e.map_err(|e| anyhow!("{}: {}", dir.display(), crate::walk::why(&e)))?;
                // what the system leaves in every folder
                let ours = e.file_name() != ".DS_Store";
                ensure!(!ours, "{} is not empty; choose another folder, nothing is written over", dir.display());
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_apart_on_every_disk() {
        let mut n = Names::default();
        assert_eq!(n.give("Media", "A.mov"), "Media/A.mov");
        assert_eq!(n.give("Media", "a.MOV"), "Media/a 2.MOV");
        assert_eq!(n.give("LUTs", "A.mov"), "LUTs/A.mov");
        assert_eq!(n.give("", "x/y:z"), "x_y_z");
        assert_eq!(n.give("", ".."), "Untitled");
        assert!(clean(&"长".repeat(200)).len() <= 180);
    }
    #[test]
    fn nothing_leaves_the_folder() {
        let r = Path::new("/r");
        assert_eq!(inside(r, "Media/a.mov").unwrap(), Path::new("/r/Media/a.mov"));
        for bad in ["", "/etc/x", "../x", "a/../../x", "a\\..\\x", "a\0b", "./x"] {
            assert!(inside(r, bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn folders_have_to_be_empty() {
        let d = std::env::temp_dir().join(format!("pn-carry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        fresh_folder(&d).unwrap();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(".DS_Store"), b"").unwrap();
        fresh_folder(&d).unwrap();
        std::fs::write(d.join(".hidden"), b"").unwrap();
        assert!(fresh_folder(&d).unwrap_err().to_string().contains("not empty"));
        assert!(fresh_folder(&d.join(".hidden")).unwrap_err().to_string().contains("is a file"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
