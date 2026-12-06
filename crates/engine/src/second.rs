//! What is a second place, and a second copy: by what folders, files and disks are, not by what they are called. A folder has other names (a link, other letters on a disk that does not tell
//! them apart, the second way to the disk of the system), and whoever reads that all of it is proven erases the card.
use crate::files::{VolumeKind, volume_among};
use crate::ingest::Plan;
use pn_base::*;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Where the links of a path lead, those too that lead to what is not there yet: the next copy may make it.
fn led(p: &Path) -> PathBuf {
    let mut p = p.to_path_buf();
    for _ in 0..40 {
        let Some(at) = p.ancestors().find(|a| a.symlink_metadata().is_ok()).filter(|a| !a.exists()) else { break };
        let Ok(to) = std::fs::read_link(at) else { break };
        p = at.parent().unwrap_or(at).join(to).join(p.strip_prefix(at).unwrap_or(Path::new("")));
    }
    p
}
/// The part of a path that is there, and what comes behind it.
fn there(p: &Path) -> (PathBuf, PathBuf) {
    let at = p.ancestors().find(|a| a.exists()).unwrap_or(Path::new("/"));
    (sys::full_path(at).unwrap_or_else(|| at.to_path_buf()), p.strip_prefix(at).unwrap_or(Path::new("")).to_path_buf())
}
/// A folder, also one that is not there yet.
pub struct Folder {
    /// The part of its path that is there, and all that this lies in, the innermost first.
    lies: Vec<(u64, u64)>,
    /// The names behind it, as that disk compares them.
    rest: Vec<String>,
}
impl Folder {
    pub fn of(p: &Path) -> Folder {
        let (at, rest) = there(&led(p));
        let letters = sys::letters_count(&at);
        let name = |n: &str| if letters { sys::nfc(n).into_owned() } else { sys::nfc(n).to_lowercase() };
        Folder {
            lies: at.ancestors().filter_map(|a| std::fs::metadata(a).ok()).map(|m| (m.dev(), m.ino())).collect(),
            rest: rest.components().map(|c| name(&c.as_os_str().to_string_lossy())).collect(),
        }
    }
    /// It is that one, or lies inside of it.
    pub fn within(&self, o: &Folder) -> bool {
        let Some(of) = o.lies.first() else { return false };
        if o.rest.is_empty() { self.lies.contains(of) } else { self.lies.first() == Some(of) && self.rest.starts_with(&o.rest) }
    }
}
#[derive(Clone, PartialEq)]
struct Disk {
    name: String,
    /// It may be pulled out, as a card is.
    pulled: bool,
}
fn disk(p: &Path) -> Option<Disk> {
    let (at, rest) = there(&led(p));
    let p = at.join(rest);
    if let Some(Some(name)) = sys::pretended(&p) {
        return Some(Disk { name, pulled: true });
    }
    let all = sys::mounts();
    let from = &all.iter().filter(|m| p.starts_with(&m.path)).max_by_key(|m| m.path.len())?.from;
    // (volumes of one disk: /dev/disk4s1 and /dev/disk4s2, and /dev/disk5s1 of APFS that lies on the latter)
    let name = || from.strip_prefix("/dev/disk").map_or(&**from, |n| &from[..from.len() - n.trim_start_matches(|c: char| c.is_ascii_digit()).len()]).to_string();
    Some(Disk { name: sys::disk_under(from).map_or_else(name, |n| format!("disk {n:x}")), pulled: volume_among(&p, &all) == VolumeKind::External })
}
/// What the places of a copy have in common: one disk.
pub fn on_one_disk(plans: &[Plan]) -> Vec<String> {
    let all: Vec<Option<String>> = plans.iter().map(|p| Some(disk(&p.folder)?.name)).collect();
    let before = |k: usize| all[..k].iter().position(|d| d.is_some() && *d == all[k]);
    (1..plans.len()).filter_map(|k| Some(format!("{} and {} are on one disk: both copies are gone when it fails", plans[before(k)?].folder.display(), plans[k].folder.display()))).collect()
}
pub const SHARED: &str = "some files are no second copy: what lies there is the original or the other copy under another name, or shares its data";
const GOES: &str = "the copies lie on the disk that they were made from: whoever erases it erases them too";
/// Whether copies stay when what they were made from is gone.
#[derive(Default)]
pub struct Stays(HashMap<(u64, PathBuf), Option<Disk>>);
impl Stays {
    /// Why a file is no copy that stays; None: it is one.
    pub fn not(&mut self, from: &Path, to: &Path) -> Option<&'static str> {
        let mut on = |p: &Path| {
            let key = (std::fs::metadata(p).ok()?.dev(), p.parent()?.to_path_buf());
            self.0.entry(key).or_insert_with(|| disk(p)).clone()
        };
        if on(from).is_some_and(|d| d.pulled && on(to) == Some(d)) {
            return Some(GOES);
        }
        sys::data_of(from).is_some_and(|d| sys::data_of(to) == Some(d)).then_some(SHARED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The disk of every Mac has several containers of APFS, each with a number of its own: they are one disk.
    #[test]
    fn containers_of_one_disk() {
        let all = sys::mounts();
        let mut seen: Vec<(String, String)> = all
            .iter()
            .filter(|m| m.path == "/" || m.path.starts_with("/System/Volumes/"))
            .filter_map(|m| Some((m.from.strip_prefix("/dev/disk")?.chars().take_while(char::is_ascii_digit).collect(), disk(Path::new(&m.path))?.name)))
            .collect();
        seen.sort();
        seen.dedup();
        if seen.len() < 2 {
            return pn_base::skips::missing("a second container of APFS on the disk of the system");
        }
        assert!(seen.iter().all(|s| s.1 == seen[0].1), "{seen:?}");
    }
}
