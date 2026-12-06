//! What is never written over, whatever was agreed to: the recordings and files of a project, the project itself, what Pounce keeps for
//! itself, and what lies beside recordings. One rule for every command that writes a file, and for renders.
use pn_base::*;
use crate::model::*;
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

pub use pn_base::ground::{plain, plug_ins_lie_in};

/// The file that a path names: where it is a link, what the link points to (and so on). A link to nothing and a circle of links name no file.
pub fn real(p: &Path) -> Result<PathBuf> {
    let mut at = p.to_path_buf();
    for _ in 0..32 {
        match std::fs::read_link(&at) {
            Ok(to) => {
                let dir = at.parent().unwrap_or(Path::new("/"));
                at = if to.is_absolute() { to } else { abs_path(&dir.join(to).to_string_lossy()) };
            }
            Err(_) if at == p || std::fs::symlink_metadata(&at).is_ok() => return Ok(at),
            Err(_) => bail!("{} is a link to {}, which does not exist", p.display(), at.display()),
        }
    }
    bail!("{} is a link that leads back to itself", p.display())
}
/// Names a file has: 2 or more are hard links. 0 when it is not there.
pub fn names(p: &Path) -> u64 {
    std::fs::metadata(p).ok().filter(|m| m.is_file()).map_or(0, |m| m.nlink())
}
/// The same place, also through links and other spellings.
pub fn same(a: &Path, b: &Path) -> bool {
    let id = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    plain(a) == plain(b) || id(a).is_some() && id(a) == id(b)
}
/// Every file that a project refers to: its absolute paths, wherever they stand (media, proxies, LUTs, masks, stills).
fn referred(p: &Project) -> HashSet<String> {
    fn walk(v: &serde_json::Value, out: &mut HashSet<String>) {
        match v {
            serde_json::Value::String(s) if s.starts_with('/') && s.len() > 1 && !s.contains('\n') => _ = out.insert(s.clone()),
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = HashSet::new();
    // (what a LUT held is remembered also where nothing uses it any more)
    if let Ok(v) = serde_json::to_value(Project { luts: vec![], ..p.clone() }) {
        walk(&v, &mut out)
    }
    out
}
/// The files that a project names, and the folders that its media lie in: where nothing of it is, `never` and `among_recordings` have nothing to say for it.
pub fn named(p: &Project) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let set = |v: &mut Vec<PathBuf>| {
        v.sort_unstable();
        v.dedup()
    };
    let mut files: Vec<PathBuf> = referred(p).iter().map(|f| plain(Path::new(f))).collect();
    let mut folders: Vec<PathBuf> = p.media.values().filter_map(|m| Path::new(&m.path).parent()).map(Path::to_path_buf).collect();
    set(&mut folders);
    folders.iter_mut().for_each(|d| *d = plain(d));
    set(&mut files);
    set(&mut folders);
    (files, folders)
}
/// Folder names of camera cards: what is inside belongs to the card.
const CARD: &[&str] = &["dcim", "m4root", "xdroot", "bpav", "avchd", "bdmv", "private", "clips001", "red_crm"];
/// Files that are folders: what is inside belongs to their application.
const BUNDLES: &[&str] = &["photoslibrary", "fcpbundle", "imovielibrary", "tvlibrary", "musiclibrary", "app", "framework", "bundle", "logicx", "band", "dvr"];

/// Why nothing may be written at `path` at all.
pub fn never(p: &Project, path: &Path) -> Option<String> {
    let me = plain(path);
    if path.is_dir() {
        return Some("it is a folder".into());
    }
    for m in p.media.values() {
        for (f, what) in [(&m.path, "media of this project"), (&m.proxy_path, "the proxy of media of this project")] {
            if !f.is_empty() && same(path, Path::new(f.as_str())) {
                return Some(format!("it is {what} ('{}', media:{})", m.name, m.id));
            }
        }
    }
    if !p.path.is_empty() {
        let own = Path::new(&p.path);
        if same(path, own) {
            return Some("it is the open project; project(op=save) writes it".into());
        }
        let (dir, name, stem) = (plain(own.parent().unwrap_or(Path::new("/"))), file_name(&p.path).to_lowercase(), file_stem(&p.path).to_lowercase());
        let saves = crate::saves::all(own, Some(&p.uuid)).iter().map(|d| plain(&d.0)).collect::<Vec<_>>();
        if me == dir.join(format!(".{name}.lock")) || [dir.join(format!(".{name}.saves")), dir.join(format!(".{stem}.backups")), dir.join(format!(".{name}.shared"))].iter().chain(&saves).any(|b| me.starts_with(b)) {
            return Some("it belongs to the open project (its lock, its backups, or what those say who share it)".into());
        }
    }
    if crate::saves::inside(path) {
        return Some("it is among the backups of a project".into());
    }
    let name = |c: &Component| c.as_os_str().to_string_lossy().to_lowercase();
    if let Some(b) = path.parent().into_iter().flat_map(|d| d.components()).find(|c| BUNDLES.iter().any(|b| name(c).ends_with(&format!(".{b}")))) {
        return Some(format!("it is inside {}, which belongs to another application", b.as_os_str().to_string_lossy()));
    }
    if let Some(why) = own_folder(&me).or_else(|| ground::why_not(path)) {
        return Some(why);
    }
    // a name that is also written in the project: a LUT, a mask, a still (files that are there, so that a folder to render into is none)
    let there = std::fs::symlink_metadata(path).is_ok();
    if there && referred(p).iter().any(|f| Path::new(f).is_file() && same(path, Path::new(f))) {
        return Some("this project uses it (a LUT, a mask, a still or another source)".into());
    }
    None
}
/// Why a command writes nothing into a folder: it is Pounce's own, or a place for nobody's files (`ground`).
pub fn closed(dir: &Path) -> Option<String> {
    reserved(dir).or_else(|| ground::closed(dir))
}
/// Why nothing may go into a folder: it is Pounce's own.
pub fn reserved(dir: &Path) -> Option<String> {
    own_folder(&plain(dir)).or_else(|| crate::saves::inside(&dir.join("x")).then(|| "it is among the backups of a project".into()))
}
/// Pounce's library, caches, versions: changed by the commands for them only.
fn own_folder(me: &Path) -> Option<String> {
    let (home, cache) = (plain(&support_dir()), plain(&cache_dir()));
    if me.starts_with(&cache) {
        return Some("it is in Pounce's cache".into());
    }
    let rest = me.strip_prefix(&home).ok()?;
    let first = rest.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    // what a person makes may lie in two of them: renders of a sandbox, and baked LUTs
    let open = first == "movies" || first == "luts" && rest.components().count() > 1 && !rest.starts_with("luts/.removed") && matches!(file_ext(&rest.to_string_lossy()).as_str(), "cube" | "clf") && !me.exists();
    (!open).then(|| ground::OF_POUNCE.into())
}
/// Why what is at `path` may not be replaced although somebody agreed: it lies among recordings, and Pounce did not make it. `made`: files that
/// Pounce wrote itself.
pub fn among_recordings(p: &Project, path: &Path, made: impl Fn(&Path) -> bool) -> Option<String> {
    if std::fs::symlink_metadata(path).is_err() || made(path) {
        return None;
    }
    let dir = path.parent()?;
    if let Some(m) = p.media.values().find(|m| Path::new(&m.path).parent().is_some_and(|d| same(d, dir))) {
        return Some(format!("it lies in the folder of media of this project ('{}') and Pounce did not make it", m.name));
    }
    in_card(dir).map(|d| format!("it lies in the camera folder {d} and Pounce did not make it"))
}
/// The folder structure of a camera card that a folder is part of.
fn in_card(dir: &Path) -> Option<String> {
    let hit = |n: &str| CARD.contains(&n) || n.strip_prefix("clips").is_some_and(|x| x.len() == 3 && x.bytes().all(|b| b.is_ascii_digit()));
    // /private is a folder of the system, PRIVATE one of cards
    let dir = plain(dir);
    let n: Vec<String> = dir.components().filter_map(|c| if let Component::Normal(s) = c { Some(s.to_string_lossy().into_owned()) } else { None }).collect();
    n.iter().enumerate().find(|(i, x)| hit(x) && (*i > 0 || x.as_str() != "private")).map(|(_, x)| x.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_never_written_over() {
        let d = std::env::temp_dir().join(format!("pn-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for x in ["foot", "out", "card/DCIM/100NZ_F", "Photos Library.photoslibrary/originals"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        for f in ["foot/Take.MOV", "foot/Take.LRF", "foot/notes.txt", "out/a.mp4", "out/film.pounce", "out/look.cube", "card/DCIM/100NZ_F/x.txt"] {
            std::fs::write(d.join(f), f).unwrap();
        }
        std::os::unix::fs::symlink(d.join("foot/Take.MOV"), d.join("out/link.mov")).unwrap();
        std::fs::hard_link(d.join("foot/Take.MOV"), d.join("out/hard.mov")).unwrap();
        let s = |x: &str| d.join(x).to_string_lossy().into_owned();
        let mut p = Project { path: s("out/film.pounce"), ..Default::default() };
        p.add_media(MediaItem { name: "Take.MOV".into(), path: s("foot/Take.MOV").into(), proxy_path: s("foot/Take.LRF").into(), ..Default::default() });
        p.color.defaults.lut = s("out/look.cube").into();
        p.luts = ["out/look.cube", "out/a.mp4"].map(|f| LutFile { path: s(f), content: 1 }).to_vec();
        let no = |x: &str| never(&p, &d.join(x));
        for (f, why) in [
            ("foot/Take.MOV", "media of this project"),
            ("foot/take.mov", "media of this project"),
            ("foot/../foot/Take.MOV", "media of this project"),
            ("out/link.mov", "media of this project"),
            ("out/hard.mov", "media of this project"),
            ("foot/Take.LRF", "proxy"),
            ("out/film.pounce", "open project"),
            ("out/.film.pounce.lock", "belongs to the open project"),
            ("out/.film.backups/1.pounce", "belongs to the open project"),
            ("out/.film.pounce.saves/1.pounce", "belongs to the open project"),
            ("out/look.cube", "uses it"),
            ("out", "folder"),
            ("Photos Library.photoslibrary/originals/x.jpg", "another application"),
        ] {
            assert!(no(f).is_some_and(|w| w.contains(why)), "{f}: {:?}", no(f));
        }
        for f in ["out/a.mp4", "out/new.mov", "foot/new.srt", "out/deep/er/x.mov"] {
            assert_eq!(no(f), None, "{f}");
        }
        assert!(never(&p, &cache_dir().join("stab/x.bin")).is_some() && never(&p, &support_dir().join("session.json")).is_some());
        assert!(never(&p, &support_dir().join("LUTs/mine.cube")).is_none() && never(&p, &support_dir().join("LUTs/mine.mov")).is_some());
        // among recordings: what is new is fine, what is there stays, unless Pounce made it
        let keep = |x: &str, made: bool| among_recordings(&p, &d.join(x), |_| made);
        assert!(keep("foot/notes.txt", false).is_some_and(|w| w.contains("Take.MOV")) && keep("foot/new.srt", false).is_none());
        assert!(keep("foot/notes.txt", true).is_none() && keep("out/a.mp4", false).is_none());
        assert!(keep("card/DCIM/100NZ_F/x.txt", false).is_some_and(|w| w.contains("DCIM")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
