//! Importing media into the project: files, folders, dedupe, sidecar awareness, sensible bins.
use crate::walk::{Limits, Missed, walk};
use pn_base::*;
use pn_model::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const VIDEO_EXT: &[&str] = &[
    "mov", "mp4", "m4v", "mxf", "mkv", "webm", "mts", "m2ts", "ts", "avi", "mpg", "mpeg", "3gp", "insv", "lrf", "360", "braw", "r3d", "nev",
];
pub const AUDIO_EXT: &[&str] = &["wav", "aif", "aiff", "mp3", "m4a", "aac", "flac", "caf", "ogg", "oga", "opus", "ac3", "eac3", "ec3", "au", "m4b", "bwf"];
pub const IMAGE_EXT: &[&str] =
    &["png", "jpg", "jpeg", "tif", "tiff", "heic", "heif", "exr", "dpx", "cin", "gif", "apng", "webp", "bmp", "psd", "psb", "svg", "lottie", "avif", "jp2", "j2c", "j2k", "jph", "jhc", "jxl", "tga", "hif", "dng", "nef", "nrw", "arw", "cr2", "cr3", "raf", "orf", "rw2", "pef", "srw", "3fr", "iiq", "rwl"];
/// Documents that are pictures when somebody asks for them: not everything that lies in a folder of footage.
pub const PAGE_EXT: &[&str] = &["pdf", "ai"];
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ImportReport {
    pub imported: Vec<Id>,
    pub existing: Vec<Id>,
    pub failed: Vec<(String, String)>,
    /// Photographs that were taken at equal intervals: one clip each, unless pictures were to be single (or all to be sequences).
    pub lapses: Vec<crate::lapse::Lapse>,
    /// Stills that look like the pictures of a sequence: the first, the last, how many.
    pub alike: Vec<(String, String, usize, String)>,
    /// Stills that were to be a sequence, and why they are none: the name ends in no number (true), or stands alone.
    pub single: Vec<(String, bool)>,
    /// Names of files that have another name, under which they are in the project: this one, that one.
    pub same: Vec<(String, String)>,
    /// A rate was asked for, and nothing of it is a sequence.
    pub no_rate: bool,
    /// The bin that they were for was deleted meanwhile: they lie at the top.
    pub homeless: bool,
    /// Folders that were not looked into, and what they are.
    pub skipped: Vec<(String, &'static str)>,
    /// Files whose pictures nothing on this Mac decodes, and what their decoder says.
    pub undecoded: Vec<(String, String)>,
    /// Recordings of a curve without a formula, and the LUT of its maker that they go through now ("" = none was found).
    pub closed: Vec<(Id, String)>,
    /// The project before and after; none when nothing was added.
    pub change: Option<(ProjectRef, ProjectRef)>,
}
pub(crate) fn importable(p: &Path) -> bool {
    let e = file_ext(&p.to_string_lossy());
    (VIDEO_EXT.contains(&e.as_str()) && e != "lrf") || AUDIO_EXT.contains(&e.as_str()) || IMAGE_EXT.contains(&e.as_str()) || e == "json" && pn_media::is_lottie(p) || pn_media::adapters::takes(p)
}
pub use crate::natives::way_round;
/// What a folder inside of others is that holds no recordings of people. (One that is named itself is looked into.)
fn aside(p: &Path) -> Option<&'static str> {
    let name = file_name(&p.to_string_lossy()).to_lowercase();
    let above = p.parent().map_or(String::new(), |d| file_name(&d.to_string_lossy()).to_lowercase());
    // of volumes: Windows, macOS, Linux and what serves files
    const SYSTEM: [&str; 16] = [
        "$recycle.bin", "recycler", "recycled", "system volume information", "$windows.~bt", "__macosx", "lost+found", "network trash folder", "temporary items", "thevolumesettingsfolder", "backups.backupdb", "desktop folder", "#recycle", "@recycle",
        "@eadir", "#snapshot",
    ];
    if SYSTEM.contains(&name.as_str()) || name.strip_prefix("found.").is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit())) {
        return Some("a folder of the system");
    }
    // folders that are one document or program for people, with pictures and sounds of their own in them
    const PACKAGES: [&str; 29] = [
        "app", "appex", "bundle", "framework", "plugin", "kext", "component", "vst", "vst3", "aaxplugin", "pkg", "mpkg", "saver", "prefpane", "photoslibrary", "photolibrary", "migratedphotolibrary", "aplibrary",
        "theater", "tvlibrary", "musiclibrary", "lrdata", "lrlibrary", "cocatalog", "band", "dvdmedia", "sparsebundle", "backupbundle", "rtfd",
    ];
    let ext = file_ext(&name);
    if (PACKAGES.contains(&ext.as_str()) || crate::natives::FOLDERS.contains(&ext.as_str())) && name.len() > ext.len() + 1 {
        return Some("a package of an application");
    }
    // small pictures that cameras make of their recordings
    match (above.as_str(), name.as_str()) {
        // Sony, AVCHD, DJI, P2
        (_, "thmbnl" | "avchdtn" | "thumbnails" | ".thumbnails") | ("misc", "thm") | ("contents", "icon") => Some("thumbnails of a camera"),
        _ => None,
    }
}
/// Files to import: folders with everything in them in the order of names (hidden and camera-junk files skipped), every file once whatever the
/// ways that lead to it; and what could not be looked into.
pub fn expand_all(paths: &[String], cancelled: &dyn Fn() -> bool) -> (Vec<PathBuf>, Vec<Missed>) {
    let (files, missed, _) = names(paths, cancelled);
    let mut seen = HashSet::new();
    (files.into_iter().filter(|f| f.1.is_none_or(|i| seen.insert(i))).map(|f| f.0).collect(), missed)
}
/// The same with every name of every file, and what the file is.
#[allow(clippy::type_complexity)]
pub(crate) fn names(paths: &[String], cancelled: &dyn Fn() -> bool) -> (Vec<(PathBuf, Option<(u64, u64)>)>, Vec<Missed>, Vec<(String, &'static str)>) {
    use std::os::unix::fs::MetadataExt;
    let (mut out, mut missed) = (vec![], vec![]);
    let skipped = std::cell::RefCell::new(vec![]);
    let enter = |d: &Path| match aside(d) {
        Some(what) => {
            skipped.borrow_mut().push((d.to_string_lossy().into_owned(), what));
            false
        }
        None => true,
    };
    for p in paths {
        let p = abs_path(p);
        match std::fs::metadata(&p) {
            Ok(m) if m.is_dir() => {
                let w = walk(&p, Limits::default(), &enter, cancelled);
                missed.extend(w.missed);
                out.extend(w.found.into_iter().filter(|f| importable(&f.path)).map(|f| (f.path, Some(f.id))));
            }
            // what is not there, or has no facts, says so when it is probed
            m => out.push((p, m.ok().map(|m| (m.dev(), m.ino())))),
        }
    }
    let mut seen = HashSet::new();
    out.retain(|f| seen.insert(f.0.clone()));
    let mut skipped = skipped.into_inner();
    skipped.sort();
    skipped.dedup();
    (out, missed, skipped)
}
pub fn expand(paths: &[String]) -> Vec<PathBuf> {
    expand_all(paths, &|| false).0
}
/// What importing a file would add to the project; the project is not touched.
pub fn item(f: &Path) -> Result<MediaItem> {
    item_as(f, Decode::default())
}
/// The facts of a file, read the way an item is.
pub fn facts(m: &MediaItem, f: &Path) -> Result<MediaInfo> {
    facts_as(m, f, m.pictures())
}
/// The same of other pictures: those that it would be made of.
pub fn facts_as(m: &MediaItem, f: &Path, how: Pictures) -> Result<MediaInfo> {
    let mut x = MediaItem { info: pn_media::probe_as(f, &Decode { pictures: how, ..m.decode.source() })?, decode: pn_model::decode::Decode { turn: 0, start_tc: None, ..m.decode }, ..Default::default() };
    if x.decode.par > 0 {
        // what the file says, for when the choice is taken back
        if let Some(own) = x.info.video.first().map(|v| v.par) {
            x.info.meta.insert("pixel_aspect".into(), format!("{own}"));
        }
        x.set_aspect(1.0);
    }
    x.set_turn(m.decode.turn);
    if let Some(t) = m.decode.start_tc {
        x.set_start_tc(Some((t, m.info.drop_frame)));
        // at the rate that was set with it where the file says none (time code in the sound, media_analyze op=ltc)
        if x.info.tc_rate.is_none() {
            x.info.tc_rate = m.info.tc_rate
        }
    }
    for w in pn_model::load::settle_media(&mut x) {
        logw!("media", "{}: {w}", f.display())
    }
    Ok(x.info)
}
/// `item` of a file that is read in a certain way.
pub fn item_as(f: &Path, decode: Decode) -> Result<MediaItem> {
    let path = f.to_string_lossy().into_owned();
    let info = pn_gpu::autorelease(|| pn_media::probe_as(f, &decode))?;
    // the low-resolution copy that cameras put beside their files
    let proxy_path = crate::proxies::of_camera(f, &info).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut m = MediaItem { name: file_name(&path).into(), path, info, proxy_path, decode: Decode { pictures: Pictures::Auto, ..decode }, ..Default::default() };
    if let Some(n) = crate::lapse::name(&m) {
        m.name = n;
    }
    Ok(m)
}
/// Progress of an import: files done and in all.
pub struct Watch<'a> {
    pub progress: &'a (dyn Fn(usize, usize, &str) + Sync),
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
    /// Only look: the project stays as it is.
    pub dry: bool,
    /// The project that it is for (`Document::opened`); None = whichever is open at the end.
    pub opened: Option<u64>,
    /// What else is done with what came, in the same step of the history.
    pub then: Option<&'a Then<'a>>,
    /// Files that lie where another one lay that is gone: one that is another recording than the item of its path is a new one.
    pub anew: &'a [PathBuf],
    /// Many photos of camera RAW come in parts, the first after a second: they can be looked at and changed while the rest is read. One step of the history, as long as nothing
    /// else is done.
    pub soon: bool,
}
pub type Then<'a> = dyn Fn(&mut Project, &[Id]) -> Result<()> + 'a;
impl Watch<'_> {
    pub fn none() -> Watch<'static> {
        Watch { progress: &|_, _, _| {}, cancelled: &|| false, dry: false, opened: None, then: None, anew: &[], soon: false }
    }
}
/// Items by the path they are known under (of a sequence that of its first picture), whether they are sequences, and which part of the file they are.
type What = (String, bool, u16);
struct Known(HashMap<What, Vec<Arc<MediaItem>>>);
impl Known {
    fn of(p: &Project, anew: &[PathBuf]) -> Known {
        let mut k = Known(HashMap::new());
        // (the same recording that was away and is there again is what it was)
        let other = |m: &MediaItem| {
            let at = Path::new(&m.path);
            let was = m.imported().fingerprint;
            anew.iter().any(|f| f == at) && was != 0 && pn_media::fingerprint(at).is_ok_and(|f| f != was)
        };
        p.media.values().filter(|m| !other(m)).for_each(|m| k.0.entry(Known::key(m)).or_default().push(m.clone()));
        k
    }
    fn key(m: &MediaItem) -> What {
        match m.pictures() {
            Pictures::Run { .. } => (Known::run(Path::new(&m.path)), true, m.decode.part),
            _ => (m.path.clone(), false, m.decode.part),
        }
    }
    /// What the pictures of a sequence are called but for their numbers.
    fn run(path: &Path) -> String {
        numbered::Numbered::any(path).map_or_else(|| path.to_path_buf(), |n| n.dir.join(format!("{}#{}", n.prefix, n.ext))).to_string_lossy().into_owned()
    }
    /// The item of a file, also when the file was reached through a link.
    fn find(&self, path: &Path, d: &Decode) -> Option<Id> {
        let run = matches!(d.pictures, Pictures::Run { .. });
        let key = |p: &Path| (if run { Known::run(p) } else { p.to_string_lossy().into_owned() }, run, d.part);
        let of = |p: &Path| self.0.get(&key(p)).and_then(|v| v.iter().find(|m| Known::same(m, d))).map(|m| m.id);
        of(path).or_else(|| of(&std::fs::canonicalize(path).ok()?))
    }
    /// The sequence that a picture is one of, or (false) whose numbers go on with it.
    fn member(&self, path: &Path, d: &Decode) -> Option<(Id, bool)> {
        let (n, k) = numbered::Numbered::of(path)?;
        let v = self.0.get(&(Known::run(path), true, d.part))?;
        v.iter().find_map(|m| match m.pictures() {
            Pictures::Run { first, frames, .. } if k >= first && (first + frames as i64..k).all(|j| n.has(j)) => Some((m.id, k < first + frames as i64)),
            _ => None,
        })
    }
    /// Sequences that begin with the same picture are one where one of them only grew, or lost its end, since it was imported (or its beginning, and was
    /// taken so).
    fn same(m: &MediaItem, d: &Decode) -> bool {
        let (Pictures::Run { first, frames, rate, .. }, Pictures::Run { first: begins, frames: now, .. }) = (m.pictures(), d.pictures) else { return true };
        if d.rate.is_some() && d.rate != rate {
            return false;
        }
        let Some(n) = numbered::Numbered::any(Path::new(&m.path)) else { return true };
        let (end, ended) = (begins + now as i64, first + frames as i64);
        if !(first..ended).contains(&begins) || (first..begins).any(|k| n.has(k)) {
            return false;
        }
        match end.cmp(&ended) {
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Greater => !m.imported().meta.contains_key("sequence.after"),
            std::cmp::Ordering::Less => !n.has(end),
        }
    }
}
/// Probe in parallel, then add everything as one undoable edit. The folders among the paths stay folders, as bins, when `bins` is set.
pub fn import(doc: &Document, paths: &[String], bin: Id, bins: bool) -> Result<ImportReport> {
    import_watched(doc, paths, bin, &if bins { folders(paths) } else { vec![] }, "", &Watch::none())
}
/// The folders among these paths.
pub fn folders(paths: &[String]) -> Vec<PathBuf> {
    paths.iter().map(|p| abs_path(p)).filter(|p| p.is_dir()).collect()
}
/// Names of the bins that keep the place of a file: the folder that was imported, then every folder inside it down to the one it lies in.
fn levels(files: &[PathBuf], roots: &[PathBuf]) -> HashMap<PathBuf, Vec<String>> {
    let dirs: HashSet<&Path> = files.iter().filter_map(|f| f.parent()).collect();
    let name = |x: &Path| x.file_name().map_or_else(|| x.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    let root_of = |d: &Path| roots.iter().filter(|r| d.starts_with(r)).min_by_key(|r| r.as_os_str().len());
    let of = |d: &&Path| {
        let root = root_of(d)?;
        let mut v: Vec<String> = d.ancestors().take_while(|x| x.starts_with(root)).map(name).collect();
        v.reverse();
        Some((d.to_path_buf(), v))
    };
    dirs.iter().filter_map(of).collect()
}
/// `roots`: folders that become bins with the folders in them. `label` names the step in the history; "" = the number of items.
pub fn import_watched(doc: &Document, paths: &[String], bin: Id, roots: &[PathBuf], label: &str, w: &Watch) -> Result<ImportReport> {
    import_numbers(doc, paths, bin, roots, label, Default::default(), w)
}
/// `import_watched` that says what numbered pictures are.
pub fn import_numbers(doc: &Document, paths: &[String], bin: Id, roots: &[PathBuf], label: &str, how: crate::lapse::Numbers, w: &Watch) -> Result<ImportReport> {
    // a folder that is the project of another program is one document: what to export there is said, and nothing of its insides comes
    let (others, paths): (Vec<String>, Vec<String>) = paths.iter().cloned().partition(|p| crate::natives::folder(&abs_path(p)));
    let others: Vec<(String, String)> = others.iter().map(|p| abs_path(p)).filter_map(|p| Some((p.to_string_lossy().into_owned(), way_round(&p)?))).collect();
    ensure!(others.is_empty() || !paths.is_empty(), "could not import: {}", others.iter().map(|f| format!("{}: {}", f.0, f.1)).collect::<Vec<_>>().join("; "));
    let (files, mut missed, skipped) = names(&paths, w.cancelled);
    missed.extend(others);
    let files: Vec<PathBuf> = files.into_iter().map(|f| f.0).collect();
    ensure!(!(w.cancelled)(), "cancelled; nothing was imported");
    if files.is_empty() {
        let why = missed.iter().map(|m| format!("{}: {}", m.0, m.1)).chain(skipped.iter().map(|m| match way_round(Path::new(&m.0)).filter(|_| crate::natives::folder(Path::new(&m.0))) {
            Some(way) => format!("{}: {way}", m.0),
            None => format!("{}: {}, which is left out of folders", m.0, m.1),
        })).collect::<Vec<_>>().join("; ");
        bail!("nothing to import in {}{}", paths.join(", "), if why.is_empty() { String::new() } else { format!(" ({why})") });
    }
    let mut rep = ImportReport { failed: missed, skipped, ..Default::default() };
    let levels = levels(&files, roots);
    let named: HashSet<PathBuf> = paths.iter().map(|p| abs_path(p)).collect();
    let taken = crate::lapse::gather(files, &named, how);
    rep.failed.extend(taken.failed);
    rep.alike = taken.alike;
    (rep.single, rep.same) = (taken.single, taken.same);
    rep.no_rate = how.rate.is_some() && !taken.take.iter().any(|t| matches!(t.1.pictures, Pictures::Run { .. }));
    let snap = doc.snapshot_in(w.opened)?;
    let known = Known::of(&snap, w.anew);
    // each with what was asked for, and how it is read
    let mut todo: Vec<(PathBuf, Decode, Decode)> = vec![];
    // a picture of a clip that is there comes with it, unless it was named by itself; where the numbers go on, the intervals of all of them say
    // whether what came later is of it
    let member = |f: &Path, d: &Decode| {
        let alone = !matches!(d.pictures, Pictures::Run { .. });
        if how.runs == Numbered::Auto && alone && !named.contains(f) { known.member(f, d) } else { None }
    };
    let longer: HashSet<Id> = taken.take.iter().filter_map(|(f, d)| member(f, d)).filter(|x| !x.1).map(|x| x.0).collect();
    for (f, d) in taken.take {
        let part = member(&f, &d).filter(|x| x.1 && !longer.contains(&x.0)).map(|x| x.0);
        match part.or_else(|| known.find(&f, &d)) {
            Some(id) if rep.existing.contains(&id) => {}
            Some(id) => rep.existing.push(id),
            None => {
                // runs of pictures that say nothing about time go at the rate of what is being edited
                let rate = snap.active().map_or(snap.default_rate, |s| s.rate);
                let silent = matches!(d.pictures, Pictures::Run { .. }) && !pn_media::is_film(&f);
                todo.push((f, d, Decode { rate: d.rate.or(silent.then_some(rate)), ..d }))
            }
        }
    }
    let all = todo.len();
    let parts = in_parts(&mut todo, how, w);
    static PASS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // (parts are one step of the history)
    let pass = if parts.len() > 1 { format!("pass:import {}", PASS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) } else { String::new() };
    let (mut begun, mut came, count) = (0, None, parts.len());
    for (k, n) in parts.into_iter().enumerate() {
        let (todo, last) = (&todo[begun..begun + n], k + 1 == count);
        let undecoded = parking_lot::Mutex::new(Vec::new());
        let results: Vec<(PathBuf, Decode, Result<MediaItem>)> = {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let out = parking_lot::Mutex::new(Vec::new());
            std::thread::scope(|s| {
                for _ in 0..todo.len().clamp(1, 8) {
                    s.spawn(|| {
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some((f, asked, d)) = todo.get(i) else { break };
                            if (w.cancelled)() {
                                break;
                            }
                            let r = item_as(f, *d);
                            if let Some(e) = r.as_ref().ok().and_then(|m| pn_gpu::autorelease(|| pn_media::undecoded(f, &m.info, m.source()))) {
                                undecoded.lock().push((f.to_string_lossy().into_owned(), e))
                            }
                            let mut o = out.lock();
                            o.push((i, f.clone(), *asked, r));
                            (w.progress)(begun + o.len(), all, file_name(&f.to_string_lossy()));
                        }
                    });
                }
            });
            let mut v = out.into_inner();
            v.sort_by_key(|x| x.0);
            v.into_iter().map(|(_, f, asked, r)| (f, asked, r)).collect()
        };
        if (w.cancelled)() {
            // (what came before goes again, where nothing was done since)
            let back = came.is_none_or(|rev| doc.step_if(Some(rev), -1).is_ok_and(|n| n > 0));
            ensure!(back, "cancelled; {} photos had come before and are there: something else was done since", rep.imported.len());
            bail!("cancelled; nothing was imported")
        }
        rep.undecoded.extend(undecoded.into_inner());
        rep.undecoded.sort();
        begun += n;
        let mut items = vec![];
        for (f, asked, r) in results {
            match r {
                Ok(m) => items.push((f, asked, MediaItem { bin, ..m })),
                Err(e) => rep.failed.push((f.to_string_lossy().into_owned(), crate::natives::instead(&f).filter(|_| f.is_file() || crate::natives::folder(&f)).unwrap_or_else(|| format!("{e:#}")))),
            }
        }
        if items.is_empty() {
            ensure!(
                !rep.existing.is_empty() || !rep.imported.is_empty() || !last,
                "could not import: {}",
                rep.failed.iter().map(|f| format!("{}: {}", f.0, f.1)).collect::<Vec<_>>().join("; ")
            );
            continue;
        }
        let mut lapses = crate::lapse::lapses(&items.iter().map(|x| x.2.clone()).collect::<Vec<_>>());
        if how.runs == Numbered::Auto {
            // their intervals say what they are: one clip, at the place of the first of them
            for l in &mut lapses {
                let t = crate::numbers::gather(l.files.clone(), &HashSet::new(), Numbered::Run);
                let [x] = &t.take[..] else { continue };
                let asked = Decode { pictures: x.pictures, numbered: Numbered::Run, rate: how.rate, ..Default::default() };
                let rate = asked.rate.or(Some(snap.active().map_or(snap.default_rate, |s| s.rate)));
                let Ok(m) = item_as(&x.path, Decode { rate, ..asked }) else { continue };
                let its = |i: &(PathBuf, Decode, MediaItem)| l.files.contains(&PathBuf::from(&i.2.path));
                let Some(at) = items.iter().position(its) else { continue };
                let mut k = 0;
                items.retain(|i| !its(i) || { k += 1; false });
                items.insert(at, (x.path.clone(), asked, MediaItem { bin, ..m }));
                l.one_clip = k > 0;
            }
        }
        rep.lapses.extend(lapses);
        items.retain(|(f, asked, m)| match member(f, asked).filter(|x| x.1).map(|x| x.0).or_else(|| known.find(Path::new(&m.path), asked)) {
            Some(id) => {
                if !rep.existing.contains(&id) {
                    rep.existing.push(id)
                }
                false
            }
            None => true,
        });
        if items.is_empty() {
            continue;
        }
        // the maker's own LUT, where it is there (folders are looked through only for it)
        let library = items.iter().any(|x| pn_color::closed(x.2.color_space()).is_some()).then(|| crate::looks::scan(&crate::looks::roots(&snap)));
        let mut closed = vec![];
        let n = rep.imported.len() + items.len();
        let label = if label.is_empty() { format!("Import {n} item(s)") } else { label.replace("{n}", &n.to_string()) };
        let mut existing = vec![];
        let mut change = None;
        let mut homeless = false;
        let mut bring = |p: &mut Project| {
            let before = Arc::new(p.clone());
            homeless = bin != 0 && !p.bins.iter().any(|b| b.id == bin);
            if homeless {
                items.iter_mut().for_each(|x| x.2.bin = 0)
            }
            // another import may have brought some of them while these were probed
            let known = Known::of(p, w.anew);
            items.retain(|(_, asked, m)| match known.find(Path::new(&m.path), asked) {
                Some(id) => {
                    existing.push(id);
                    false
                }
                None => true,
            });
            let ids = add(p, std::mem::take(&mut items).into_iter().map(|(f, _, m)| (f, m)).collect(), &levels);
            if let Some(lib) = &library {
                closed = ids.iter().filter_map(|id| through_lut(p, lib, *id)).collect()
            }
            if let Some(then) = w.then {
                then(p, &ids)?
            }
            change = Some((before, Arc::new(p.clone())));
            Ok(ids)
        };
        let ids = if w.dry {
            bring(&mut Project::clone(&*doc.snapshot_in(w.opened)?))?
        } else {
            let (ids, rev) = doc.edit_in(w.opened, None, &label, &pass, bring)?;
            came = Some(rev);
            ids
        };
        rep.imported.extend(ids);
        rep.change = match (rep.change.take(), change) {
            (Some((before, _)), Some((_, after))) => Some((before, after)),
            (a, b) => b.or(a),
        };
        rep.closed.extend(closed);
        rep.homeless |= homeless;
        rep.existing.extend(existing);
    }
    Ok(rep)
}
/// How many of the files come at a time, in this order. One part, unless there are many photos of camera RAW: the system takes 50 ms of the processor to open one.
fn in_parts(todo: &mut Vec<(PathBuf, Decode, Decode)>, how: crate::lapse::Numbers, w: &Watch) -> Vec<usize> {
    let raw = |x: &(PathBuf, Decode, Decode)| pn_media::is_raw_photo(&x.0) && !matches!(x.1.pictures, Pictures::Run { .. });
    let all = todo.len();
    if !w.soon || w.dry || w.then.is_some() || todo.iter().filter(|x| raw(x)).count() < 2 * FIRST || todo.iter().any(|x| pn_media::is_film(&x.0)) {
        return vec![all];
    }
    // photos that were taken at equal intervals are looked at together: what they say of their time is read in no time
    let together: HashSet<PathBuf> = match how.runs {
        Numbered::Auto => {
            let said = |f: &PathBuf| {
                let info = MediaInfo { video: vec![VideoStream { codec: "image".into(), frames: 1, ..Default::default() }], meta: pn_gpu::autorelease(|| pn_media::taken(f)).map(|t| ("date".to_string(), t)).into_iter().collect(), ..Default::default() };
                MediaItem { path: f.to_string_lossy().into_owned(), info, ..Default::default() }
            };
            let files: Vec<&PathBuf> = todo.iter().filter(|x| raw(x)).map(|x| &x.0).collect();
            let items = std::thread::scope(|s| {
                let each: Vec<_> = files.chunks(files.len().div_ceil(8)).map(|f| s.spawn(move || f.iter().map(|f| said(f)).collect::<Vec<_>>())).collect();
                each.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect::<Vec<_>>()
            });
            crate::lapse::lapses(&items).into_iter().flat_map(|l| l.files).collect()
        }
        _ => HashSet::new(),
    };
    // (the order of each stays what it was)
    let (soon, rest): (Vec<_>, Vec<_>) = std::mem::take(todo).into_iter().partition(|x| raw(x) && !together.contains(&x.0));
    let mut left = soon.len();
    todo.extend(soon);
    todo.extend(rest);
    let (mut out, mut n) = (vec![], FIRST);
    while left > 0 {
        // (what is left over is no part of its own)
        let k = if left < 2 * n { left } else { n };
        out.push(k);
        left -= k;
        n *= 2
    }
    let rest = all - out.iter().sum::<usize>();
    out.extend((rest > 0).then_some(rest));
    out
}
/// Photos of the first part; each one after it has twice as many.
const FIRST: usize = 32;
/// A recording of a curve without a formula goes through the LUT of its maker, unless something was said for its camera; which one that is.
fn through_lut(p: &mut Project, lib: &crate::looks::Library, id: Id) -> Option<(Id, String)> {
    let m = p.media.get(&id)?;
    pn_color::closed(m.color_space())?;
    if p.rule_of(m).is_some_and(|r| r.pipeline.mode != PipelineMode::Inherit) {
        return Some((id, p.resolve_pipeline(None, Some(m)).lut));
    }
    let Some(pl) = crate::looks::closed_pipeline(lib, m) else { return Some((id, String::new())) };
    let lut = pl.lut.clone();
    p.media_mut(id).ok()?.pipeline = pl;
    Some((id, lut))
}
/// Adds probed files to a project; `levels`: bins by folder, inside the bin of the item.
fn add(p: &mut Project, items: Vec<(PathBuf, MediaItem)>, levels: &HashMap<PathBuf, Vec<String>>) -> Vec<Id> {
    let mut ids = vec![];
    for (f, mut m) in items {
        for d in f.parent().and_then(|d| levels.get(d)).into_iter().flatten() {
            m.bin = match p.bins.iter().find(|b| sys::same_name(&b.name, d) && b.parent == m.bin && b.query.is_empty() && !b.trash) {
                Some(b) => b.id,
                None => {
                    let id = p.new_id();
                    p.bins.push(Bin { id, name: d.clone(), parent: m.bin, ..Default::default() });
                    id
                }
            };
        }
        // first video decides defaults of an untouched project
        if p.media.is_empty() && p.sequences.is_empty() && !p.default_chosen {
            if let Some(v) = m.info.video.first().filter(|_| !m.info.is_still()) {
                if let Some(f) = pn_model::edit::timeline_format(v) {
                    (p.default_rate, p.default_w, p.default_h) = f
                }
            }
        }
        ids.push(p.add_media(m));
    }
    ids
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::{close, tmp};
    /// A second of silence.
    fn wav(p: &Path) {
        let data = [0u8; 9600];
        let mut w = b"RIFF".to_vec();
        w.extend((36 + data.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(48000u32.to_le_bytes());
        w.extend(96000u32.to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, w).unwrap();
    }
    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }
    /// Q-016: every file once, every folder one bin, however many import the folder at once.
    #[test]
    fn a_folder_imported_by_many_at_once() {
        let d = tmp("import-many");
        for i in 0..6 {
            wav(&d.join(format!("Day {}/A{i}.wav", i % 2 + 1)));
        }
        for _ in 0..5 {
            let doc = Document::new(Project::default());
            let reps: Vec<ImportReport> = std::thread::scope(|t| {
                let (doc, d) = (&doc, &d);
                // whole, in part, and by single files
                let sets = [vec![s(d)], vec![s(&d.join("Day 1")), s(d)], vec![s(&d.join("Day 2/A1.wav")), s(&d.join("Day 2"))], vec![s(d)]];
                let h: Vec<_> = sets.into_iter().map(|p| t.spawn(move || import(doc, &p, 0, true).unwrap())).collect();
                h.into_iter().map(|h| h.join().unwrap()).collect()
            });
            let p = doc.snapshot();
            let mut paths: Vec<&str> = p.media.values().map(|m| m.path.as_str()).collect();
            paths.sort();
            paths.dedup();
            assert_eq!((p.media.len(), paths.len()), (6, 6));
            // whoever came first decided the place; no folder is there twice in one place
            let mut bins: Vec<(Id, &str)> = p.bins.iter().map(|b| (b.parent, b.name.as_str())).collect();
            let n = bins.len();
            bins.sort();
            bins.dedup();
            assert_eq!(n, bins.len(), "{bins:?}");
            for m in p.media.values() {
                let b = p.bins.iter().find(|b| b.id == m.bin).expect("a bin");
                assert!(m.path.contains(&format!("/{}/", b.name)), "{} in {}", m.path, b.name);
            }
            assert_eq!(reps.iter().map(|r| r.imported.len()).sum::<usize>(), 6);
            // everybody is told about every file that was asked for
            assert_eq!((reps[0].imported.len() + reps[0].existing.len(), reps[2].imported.len() + reps[2].existing.len()), (6, 3));
            assert!(pn_model::validate::validate(&p).is_empty());
        }
    }
    /// What cameras and systems leave beside recordings is neither imported nor called a failure; a broken recording among good ones is named,
    /// with its reason, and the others are there.
    #[test]
    fn junk_is_skipped_and_broken_files_are_named() {
        let d = tmp("import-junk").join("CARD");
        for f in ["A001.wav", "CLIP/B001.wav", "CLIP/C001.WAV"] {
            wav(&d.join(f));
        }
        let junk = [
            "._A001.wav", ".DS_Store", ".hidden.wav", "CLIP/._B001.wav", "CLIP/B001M01.XML", "CLIP/C0001.THM", "DCIM/DJI_0001.LRF", "DCIM/DJI_0001.SRT", "DCIM/GX010001.LRV", "MEDIAPRO.XML",
            "notes.txt", "Thumbs.db", "CLIP/B001.bim", ".Trashes/gone.wav", ".Spotlight-V100/x.wav",
        ];
        for f in junk {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            // some of it has the content of a recording
            if f.ends_with(".wav") { wav(&d.join(f)) } else { std::fs::write(d.join(f), b"junk").unwrap() }
        }
        let broken = [("broken.mov", &b"this is no movie at all"[..]), ("CLIP/empty.wav", &[]), ("CLIP/short.mp4", b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom")];
        for (f, data) in broken {
            std::fs::write(d.join(f), data).unwrap();
        }
        let doc = Document::new(Project::default());
        let r = import(&doc, &[s(&d)], 0, true).unwrap();
        let p = doc.snapshot();
        let mut got: Vec<&str> = p.media.values().map(|m| m.name.as_str()).collect();
        got.sort();
        assert_eq!(got, ["A001.wav", "B001.wav", "C001.WAV"]);
        assert_eq!((r.imported.len(), r.existing.len()), (3, 0));
        let mut failed: Vec<&str> = r.failed.iter().map(|f| f.0.rsplit('/').next().unwrap()).collect();
        failed.sort();
        assert_eq!(failed, ["broken.mov", "empty.wav", "short.mp4"], "{:?}", r.failed);
        assert!(r.failed.iter().all(|f| f.1.len() > 5), "each has a reason: {:?}", r.failed);
        // the same by name, one by one: what was asked for by name is never skipped without a word
        let doc = Document::new(Project::default());
        let r = import(&doc, &[s(&d.join("broken.mov")), s(&d.join("A001.wav"))], 0, false).unwrap();
        assert_eq!((r.imported.len(), r.failed.len()), (1, 1));
        assert!(r.failed[0].0.ends_with("broken.mov"));
    }
    /// What systems, applications and cameras keep beside recordings is left out of folders, counted and named; what was named itself is read.
    #[test]
    fn folders_of_systems_and_packages_are_left_out() {
        let d = tmp("import-aside").join("DISK");
        for f in ["DCIM/100NZ_F/A.wav", "Windows/B.wav", "apps/C.wav", "ICON/D.wav", "thm/E.wav", "My.app.wav/F.wav", "found/G.wav", "app/H.wav"] {
            wav(&d.join(f));
        }
        let aside = [
            ("$RECYCLE.BIN/S-1-5-21/$R1.wav", "a folder of the system"), ("System Volume Information/x.wav", "a folder of the system"), ("__MACOSX/DCIM/x.wav", "a folder of the system"), ("FOUND.000/x.wav", "a folder of the system"),
            ("lost+found/x.wav", "a folder of the system"), ("DCIM/@eaDir/x.wav", "a folder of the system"), ("Tools/Player.app/Contents/Resources/beep.wav", "a package of an application"),
            ("Pictures/Photos Library.photoslibrary/resources/derivatives/x.wav", "a package of an application"), ("iMovie Library.imovielibrary/x.wav", "a package of an application"), ("Cut.fcpbundle/x.wav", "a package of an application"),
            ("PRIVATE/M4ROOT/THMBNL/x.wav", "thumbnails of a camera"), ("PRIVATE/AVCHD/AVCHDTN/x.wav", "thumbnails of a camera"), ("MISC/THM/100/x.wav", "thumbnails of a camera"), ("CONTENTS/ICON/x.wav", "thumbnails of a camera"),
        ];
        for (f, _) in aside {
            wav(&d.join(f));
        }
        let doc = Document::new(Project::default());
        let r = import(&doc, &[s(&d)], 0, true).unwrap();
        let p = doc.snapshot();
        let mut got: Vec<&str> = p.media.values().map(|m| m.name.as_str()).collect();
        got.sort();
        assert_eq!(got, ["A.wav", "B.wav", "C.wav", "D.wav", "E.wav", "F.wav", "G.wav", "H.wav"]);
        assert_eq!(r.skipped.len(), aside.len(), "{:?}", r.skipped);
        for (f, what) in aside {
            let of = r.skipped.iter().find(|x| d.join(f).starts_with(&x.0)).unwrap_or_else(|| panic!("{f} is not named"));
            assert_eq!(of.1, what, "{f}");
        }
        // named itself: read, unless it is the project of another program; a folder with nothing else says why there is nothing
        let doc = Document::new(Project::default());
        let r = import(&doc, &[s(&d.join("Pictures/Photos Library.photoslibrary")), s(&d.join("$RECYCLE.BIN")), s(&d.join("Cut.fcpbundle"))], 0, false).unwrap();
        assert_eq!((r.imported.len(), r.skipped.len(), r.failed.len()), (2, 0, 1));
        assert!(r.failed[0].0.ends_with("Cut.fcpbundle") && r.failed[0].1.contains("only Final Cut Pro reads"), "{:?}", r.failed);
        let e = import(&Document::new(Project::default()), &[s(&d.join("Tools"))], 0, false).unwrap_err().to_string();
        assert!(e.contains("Player.app") && e.contains("a package of an application"), "{e}");
    }
    /// Folders stay folders, below the bin that is open; what only leads to another folder is no level.
    #[test]
    fn folders_are_kept_as_bins() {
        let d = tmp("import-tree").join("Iceland");
        for f in ["Day 1/Zf/DCIM/100NZ_F/A.wav", "Day 1/Sound/B.wav", "Day 2/C.wav", "D.wav"] {
            wav(&d.join(f));
        }
        let lone = tmp("import-lone").join("E.wav");
        wav(&lone);
        let mut p = Project::default();
        let home = p.new_id();
        p.bins.push(Bin { id: home, name: "Trip".into(), ..Default::default() });
        let doc = Document::new(p);
        let paths = [s(&d), s(&lone)];
        import_watched(&doc, &paths, home, &folders(&paths), "", &Watch::none()).unwrap();
        let p = doc.snapshot();
        let place = |n: &str| {
            let m = p.media.values().find(|m| m.name == n).unwrap();
            let (mut at, mut v) = (m.bin, vec![]);
            while let Some(b) = p.bins.iter().find(|b| b.id == at) {
                v.push(b.name.as_str());
                at = b.parent;
            }
            v.reverse();
            v.join(" / ")
        };
        // a folder with one folder in it is a level as the others are
        assert_eq!(place("A.wav"), "Trip / Iceland / Day 1 / Zf / DCIM / 100NZ_F");
        assert_eq!(place("B.wav"), "Trip / Iceland / Day 1 / Sound");
        assert_eq!(place("C.wav"), "Trip / Iceland / Day 2");
        assert_eq!(place("D.wav"), "Trip / Iceland");
        assert_eq!(place("E.wav"), "Trip");
        // the same again makes nothing twice
        let n = p.bins.len();
        import_watched(&doc, &paths, home, &folders(&paths), "", &Watch::none()).unwrap();
        assert_eq!(doc.snapshot().bins.len(), n);
    }
    /// The bins are the tree of the folders, and importing the folder again brings what is new in it, into its place, and nothing else.
    #[test]
    fn a_folder_is_mirrored_and_brought_up_to_date() {
        let d = tmp("import-mirror").join("Job");
        let tree = ["A.wav", "one/B.wav", "one/two/C.wav", "one/two/D.wav", "three/four/five/E.wav", "three/six/F.wav", "seven/G.wav"];
        for f in tree {
            wav(&d.join(f));
        }
        let doc = Document::new(Project::default());
        let paths = [s(&d)];
        let again = || import_watched(&doc, &paths, 0, &folders(&paths), "", &Watch::none()).unwrap();
        // of every bin the way to it, of every item the bin: what a walk through the folders finds
        let bins = || {
            let p = doc.snapshot();
            let way = |mut at: Id| {
                let mut v = vec![];
                while let Some(b) = p.bins.iter().find(|b| b.id == at) {
                    v.push(b.name.clone());
                    at = b.parent;
                }
                v.reverse();
                v.join("/")
            };
            let mut b: Vec<String> = p.bins.iter().map(|b| way(b.id)).collect();
            b.sort();
            let mut m: Vec<String> = p.media.values().map(|m| format!("{}/{}", way(m.bin), m.name)).collect();
            m.sort();
            (b, m)
        };
        let walked = |files: &[&str]| {
            let mut b = std::collections::BTreeSet::new();
            for f in files {
                for a in Path::new("Job").join(f).ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()) {
                    b.insert(a.to_string_lossy().into_owned());
                }
            }
            let mut m: Vec<String> = files.iter().map(|f| format!("Job/{f}")).collect();
            m.sort();
            (b.into_iter().collect::<Vec<_>>(), m)
        };
        assert_eq!(again().imported.len(), tree.len());
        assert_eq!(bins(), walked(&tree));
        let held = doc.snapshot();
        let r = again();
        assert_eq!((r.imported.len(), r.existing.len()), (0, tree.len()));
        assert_eq!(*doc.snapshot(), *held, "nothing new: nothing is another");
        // new files in old and in new folders
        let new = ["one/H.wav", "three/four/I.wav", "eight/nine/J.wav"];
        for f in new {
            wav(&d.join(f));
        }
        let r = again();
        assert_eq!((r.imported.len(), r.existing.len()), (3, tree.len()));
        let all: Vec<&str> = tree.iter().chain(&new).copied().collect();
        assert_eq!(bins(), walked(&all));
        let now = doc.snapshot();
        for (id, m) in &held.media {
            assert!(now.media[id] == *m, "{} is as it was", m.name);
        }
        // what a person has put elsewhere, and renamed, stays there
        doc.edit("moved", "", |p| {
            let id = p.media.values().find(|m| m.name == "C.wav").unwrap().id;
            let m = p.media.get_mut(&id).unwrap();
            let m = std::sync::Arc::make_mut(m);
            (m.bin, m.name) = (0, "mine".into());
            Ok(())
        })
        .unwrap();
        let held = doc.snapshot();
        assert_eq!(again().imported.len(), 0);
        assert_eq!(*doc.snapshot(), *held);
    }
    /// B-4, B-26: circles are walked once, one file is one item whatever leads to it, what cannot be read is told.
    #[test]
    fn links_circles_and_closed_folders() {
        let d = tmp("import-links");
        wav(&d.join("a/x.wav"));
        wav(&d.join("closed/y.wav"));
        std::os::unix::fs::symlink(&d, d.join("a/up")).unwrap();
        std::os::unix::fs::symlink(d.join("a/x.wav"), d.join("a/z.wav")).unwrap();
        close(&d.join("closed"));
        let doc = Document::new(Project::default());
        let r = import(&doc, &[s(&d), s(&d.join("a/x.wav"))], 0, false).unwrap();
        assert_eq!((r.imported.len(), r.existing.len()), (1, 0), "{r:?}");
        assert!(r.failed.len() == 1 && r.failed[0].0.ends_with("closed") && r.failed[0].1 == "permission denied", "{r:?}");
        // through another way to the same folder: it is known
        let real = std::fs::canonicalize(&d).unwrap();
        let doc = Document::new(Project::default());
        import(&doc, &[s(&real.join("a/x.wav"))], 0, false).unwrap();
        let r = import(&doc, &[s(&d.join("a/x.wav"))], 0, false).unwrap();
        assert_eq!((r.imported.len(), r.existing.len()), (0, 1));
        // nothing but a closed folder: the reason is part of the answer
        let e = import(&doc, &[s(&d.join("closed"))], 0, false).unwrap_err().to_string();
        assert!(e.contains("permission denied"), "{e}");
        let _ = tmp("import-links");
    }
    #[test]
    fn folders_do_not_go_into_smart_bins_or_the_trash() {
        let d = tmp("import-bins");
        wav(&d.join("Day/x.wav"));
        let mut p = Project::default();
        for (name, query, trash) in [("Day", "kind:audio", false), ("Day", "", true)] {
            let id = p.new_id();
            p.bins.push(Bin { id, name: name.into(), query: query.into(), trash, ..Default::default() });
        }
        let doc = Document::new(p);
        import(&doc, &[s(&d)], 0, true).unwrap();
        let p = doc.snapshot();
        assert_eq!(p.bins.len(), 4);
        assert!(p.media.values().all(|m| p.bins.iter().any(|b| b.id == m.bin && b.query.is_empty() && !b.trash)));
    }
}
