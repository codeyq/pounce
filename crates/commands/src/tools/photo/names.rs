//! Names of files that are made of photos. Such a file says which photo it is of (a note on it, beside its bytes): written again, a photo replaces what was made of
//! itself, and never what was made of another one that has the same name, from another card or since the counter of its camera began anew; nor a file that somebody has
//! worked on since.
use super::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const NOTE: &str = "pounce.photo";
/// Stands for a number in a name.
const N: &str = "\u{1}";

/// The photo that a file was made of.
#[derive(Clone, Debug, PartialEq)]
struct Of {
    project: String,
    media: Id,
    clip: Id,
    /// What its own file holds.
    file: u64,
    /// What the file that was made of it held.
    made: u64,
}
impl Of {
    fn photo(p: &Project, x: &Photo) -> Of {
        Of { project: p.uuid.clone(), media: x.1.media, clip: x.1.id, file: p.media.get(&x.1.media).map_or(0, |m| m.info.fingerprint), made: 0 }
    }
    fn read(f: &Path) -> Option<Of> {
        let t = pn_base::sys::noted(f, NOTE)?;
        let v: Vec<&str> = t.split(' ').collect();
        let [project, media, clip, file, made] = v[..] else { return None };
        let hex = |t: &str| u64::from_str_radix(t, 16).ok();
        Some(Of { project: project.into(), media: media.parse().ok()?, clip: clip.parse().ok()?, file: hex(file)?, made: hex(made)? })
    }
    /// The file is as it was made.
    fn still(&self, f: &Path) -> bool {
        pn_media::fingerprint(f).is_ok_and(|n| n == self.made)
    }
    /// The photo of an album is the one that the file was made of.
    fn is(&self, p: &Project, x: &Photo) -> bool {
        let me = Of::photo(p, x);
        if self.project != p.uuid {
            // (a copy of the project)
            return (self.media, self.clip, self.file) == (me.media, me.clip, me.file) && me.file != 0;
        }
        // one that lies twice in an album is two; one that was taken out and put back is the same
        self.media == me.media && (self.clip == me.clip || x.0.clip(self.clip).is_none_or(|c| c.media != me.media))
    }
}
/// Says on a file which photo it was made of.
pub(super) fn note(p: &Project, x: &Photo, f: &Path) {
    write(Of::photo(p, x), f)
}
/// The same of a sidecar, which is of an item.
pub(super) fn note_item(p: &Project, media: Id, f: &Path) {
    write(Of { project: p.uuid.clone(), media, clip: 0, file: p.media.get(&media).map_or(0, |m| m.info.fingerprint), made: 0 }, f)
}
/// A sidecar says that it is of another photo. (A RAW file and the JPEG beside it have one.)
pub(super) fn of_another_item(p: &Project, media: Id, f: &Path) -> bool {
    let Some(o) = Of::read(f) else { return false };
    let at = |m: Id| p.media.get(&m).map(|m| PathBuf::from(&m.path).with_extension(""));
    match at(o.media).filter(|_| o.project == p.uuid) {
        Some(x) => Some(x) != at(media),
        None => p.media.get(&media).is_none_or(|m| m.info.fingerprint != o.file),
    }
}
fn write(o: Of, f: &Path) {
    // (a volume that keeps no notes: `Names::earlier`)
    let _ = pn_base::sys::note(f, NOTE, &format!("{} {} {} {:x} {:x}", o.project, o.media, o.clip, o.file, pn_media::fingerprint(f).unwrap_or(0)));
}
/// A file says that it was made of a photo, and is as it was made.
pub(super) fn made(f: &Path) -> bool {
    Of::read(f).is_some_and(|o| o.still(f))
}
/// A file says that it was made of another photo, or of this one and was changed since.
pub(super) fn of_another(p: &Project, x: &Photo, f: &Path) -> bool {
    Of::read(f).is_some_and(|o| !o.is(p, x) || !o.still(f))
}
/// The name is the beginning, a number between its parts, and perhaps one behind it that tells two of one name apart.
fn fits(name: &str, parts: &[&str]) -> bool {
    let Some(rest) = name.strip_prefix(parts[0]) else { return false };
    if parts.len() == 1 {
        return rest.is_empty() || rest.strip_prefix('_').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    (1..=digits).any(|k| fits(&rest[k..], &parts[1..]))
}
/// Names that are given to the files of one call.
pub(super) struct Names<'a> {
    p: &'a Project,
    folder: &'a Path,
    ext: &'a str,
    /// The name of a photo without its ending, where it has that number.
    of: &'a dyn Fn(&Clip, &str) -> String,
    taken: HashSet<String>,
    /// What is there of earlier calls and is written again, by photo: name without its ending.
    before: HashMap<Id, Vec<(String, Of)>>,
    /// Nothing else is replaced: who wrote a file that says nothing of itself is not known.
    only: bool,
    /// The volume keeps no notes: how many before a photo of its album have its name.
    silent: bool,
    earlier: HashMap<Id, usize>,
}
impl<'a> Names<'a> {
    /// `again`: what was made of these photos is replaced; `only`: and nothing else.
    pub fn new(p: &'a Project, folder: &'a Path, ext: &'a str, of: &'a dyn Fn(&Clip, &str) -> String, again: bool, only: bool) -> Names<'a> {
        let one = |e: std::fs::DirEntry| {
            let name = e.file_name().into_string().ok()?;
            let stem = name.strip_suffix(ext)?.strip_suffix('.')?.to_string();
            Some((stem, Of::read(&e.path())?))
        };
        let mut before: HashMap<Id, Vec<(String, Of)>> = HashMap::new();
        for x in std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|_| again).filter_map(one) {
            before.entry(x.1.media).or_default().push(x)
        }
        let there = folder.ancestors().find(|d| d.is_dir()).unwrap_or(folder);
        Names { p, folder, ext, of, taken: Default::default(), before, only, silent: !pn_base::sys::keeps_notes(there), earlier: Default::default() }
    }
    fn take(&mut self, stem: &str) -> Option<PathBuf> {
        let name = format!("{stem}.{}", self.ext);
        self.taken.insert(pn_base::sys::folded(&name)).then(|| self.folder.join(name))
    }
    /// The name for a photo that has this number.
    pub fn name(&mut self, x: &Photo, n: &str) -> PathBuf {
        let (pattern, stem) = ((self.of)(&x.1, N), (self.of)(&x.1, n));
        let parts: Vec<&str> = pattern.split(N).collect();
        let mut mine: Vec<(String, Of)> = self.before.get(&x.1.media).into_iter().flatten().filter(|(s, o)| fits(s, &parts) && o.is(self.p, x) && o.still(&self.folder.join(format!("{s}.{}", self.ext)))).cloned().collect();
        // (of a photo that lies twice in its album the one that is meant)
        mine.sort_by_key(|(_, o)| o.clip != x.1.id);
        if let Some(f) = mine.iter().find_map(|(s, _)| self.take(s)) {
            return f;
        }
        let mut k = 1 + if self.silent && parts.len() == 1 { self.earlier(x) } else { 0 };
        loop {
            // two of one name are told apart, and two names that are one for the disk
            let name = if k == 1 { stem.clone() } else { format!("{stem}_{k}") };
            let f = self.folder.join(format!("{name}.{}", self.ext));
            let theirs = of_another(self.p, x, &f) || self.only && !self.silent && Of::read(&f).is_none() && f.exists();
            if let Some(f) = if theirs { None } else { self.take(&name) } {
                return f;
            }
            k += 1
        }
    }
    /// Where files cannot say what they are of, a photo keeps the name that it has when its whole album is written: so many before it have the same.
    fn earlier(&mut self, x: &Photo) -> usize {
        if !self.earlier.contains_key(&x.1.id) {
            let mut n: HashMap<String, usize> = HashMap::new();
            for c in of_album(self.p, &x.0) {
                let k = n.entry(pn_base::sys::folded(&(self.of)(&c, ""))).or_default();
                self.earlier.insert(c.id, *k);
                *k += 1
            }
        }
        self.earlier.get(&x.1.id).copied().unwrap_or(0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn names_of_earlier_exports() {
        let f = |n: &str, t: &str| fits(n, &t.split(N).collect::<Vec<_>>());
        assert!(f("DSC_1", "DSC_1") && f("DSC_1_2", "DSC_1") && !f("DSC_12", "DSC_1") && !f("DSC_1_x", "DSC_1") && !f("DSC_1_", "DSC_1"));
        assert!(f("trip_0037", "trip_\u{1}") && f("trip_0037_2", "trip_\u{1}") && f("0037 a", "\u{1} a") && !f("trip_", "trip_\u{1}") && !f("trip_a", "trip_\u{1}"));
    }
    /// On a stick whose files cannot say what they are of, the second photo of a name has the same name whether it is written alone or with its album.
    #[test]
    fn where_files_say_nothing_names_are_those_of_the_album() {
        let mut p = Project::default();
        let still = || MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 6, height: 4, frames: 1, ..Default::default() }], ..Default::default() };
        let m: Vec<Id> = ["DSC_1", "DSC_2", "dsc_1"].iter().map(|n| p.add_media(MediaItem { name: format!("{n}.jpg"), info: still(), ..Default::default() })).collect();
        let clips: Vec<ClipRef> = m.iter().enumerate().map(|(i, m)| Arc::new(Clip { id: 100 + i as Id, media: *m, start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })).collect();
        let q = Arc::new(Sequence { id: 50, album: true, video: vec![Arc::new(Track { id: 51, clips: clips.clone(), ..Default::default() })], ..Default::default() });
        p.sequences.insert(50, q.clone());
        let of = |c: &Clip, _: &str| p.media.get(&c.media).map_or(String::new(), |m| file_stem(&m.name).to_string());
        let dir = Path::new("/nowhere/at/all");
        let names = |silent: bool, which: &[usize]| {
            let mut n = Names { silent, ..Names::new(&p, dir, "jpg", &of, true, false) };
            which.iter().map(|i| n.name(&(q.clone(), clips[*i].clone()), "0001").file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(names(true, &[0, 1, 2]), ["DSC_1.jpg", "DSC_2.jpg", "dsc_1_2.jpg"]);
        assert_eq!((names(true, &[2]), names(true, &[1])), (vec!["dsc_1_2.jpg".to_string()], vec!["DSC_2.jpg".to_string()]));
        assert_eq!(names(false, &[2]), ["dsc_1.jpg"]);
    }
}
