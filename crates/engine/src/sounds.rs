//! Sound library of the person at this Mac: folders of sound effects and music, their metadata, search. The files stay where they are; what
//! is known about them is one file in the support folder.
use parking_lot::Mutex;
use pn_audio::sfx;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundFile {
    pub path: String,
    pub name: String,
    /// Folders below the one that was indexed.
    pub folder: String,
    pub seconds: f64,
    pub rate: u32,
    pub channels: u32,
    pub size: u64,
    pub mtime_ns: i64,
    /// What its folder said of it (`pn_media::mark`); 0: an older list.
    #[serde(skip_serializing_if = "unknown")]
    pub mark: u64,
    /// What the file says about itself.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Given by the person.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub favourite: bool,
}
fn unknown(m: &u64) -> bool {
    *m == 0
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub roots: Vec<String>,
    pub sounds: Vec<SoundFile>,
    /// The sounds that come with Pounce were put into it, as of this edition of them (`OWN`).
    #[serde(skip_serializing_if = "never")]
    pub own: u32,
}
fn never(n: &u32) -> bool {
    *n == 0
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub found: usize,
    pub added: usize,
    pub updated: usize,
    pub gone: usize,
    pub failed: Vec<(String, String)>,
    /// Folders of the library that are not there now (their disk is away): they and their sounds stay as they are.
    pub away: Vec<String>,
}
pub fn file() -> PathBuf {
    support_dir().join("sounds.json")
}
fn cell() -> &'static Mutex<Option<Arc<Library>>> {
    static L: OnceLock<Mutex<Option<Arc<Library>>>> = OnceLock::new();
    L.get_or_init(Default::default)
}
pub fn library() -> Arc<Library> {
    let mut c = cell().lock();
    if let Some(l) = &*c {
        return l.clone();
    }
    let l = match std::fs::read(file()) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            // the list can be made again; what cannot (tags) stays in the damaged file
            let kept = file().with_extension("damaged.json");
            let kept = crate::job::free_path(&kept);
            let _ = sys::rename_new(&file(), &kept);
            logw!("sounds", "the sound library is damaged ({e}); it was moved to {}", kept.display());
            Library::default()
        }),
        Err(_) => Library::default(),
    };
    c.insert(Arc::new(l)).clone()
}
fn edit<T>(f: impl FnOnce(&mut Library) -> Result<T>) -> Result<T> {
    // (one after the other: what another thread changes meanwhile would be lost)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let mut l = (*library()).clone();
    let r = f(&mut l)?;
    write_atomic(&file(), &serde_json::to_vec(&l)?)?;
    *cell().lock() = Some(Arc::new(l));
    Ok(r)
}
// ------------------------------------------------------------------ sounds that come with Pounce
/// Raised when there are more of them.
const OWN: u32 = 1;
/// Where the sounds that come with Pounce lie, once they are made (`pn_audio::sfx`).
pub fn own_dir() -> PathBuf {
    support_dir().join("Sound").join("Pounce")
}
pub fn own_file(s: &sfx::Sound) -> PathBuf {
    own_dir().join(format!("{} {}", s.folder.0, s.folder.1)).join(format!("{} {}.wav", s.en, s.zh))
}
/// The sound that a file of that folder is.
pub fn own_of(f: &Path) -> Option<&'static sfx::Sound> {
    sfx::SOUNDS.iter().find(|s| own_file(s) == f)
}
/// One of them by what it is called.
pub fn own_named(name: &str) -> Option<&'static sfx::Sound> {
    let n = name.trim().to_lowercase().replace([' ', '-'], "_");
    sfx::SOUNDS.iter().find(|s| s.id == n || s.en.to_lowercase().replace(' ', "_") == n || s.zh == name.trim())
}
/// Its file, which is made if it is not there.
pub fn own_ready(s: &sfx::Sound) -> Result<PathBuf> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let f = own_file(s);
    if f.is_file() {
        return Ok(f);
    }
    pn_base::ground::folder(f.parent().context("no folder")?)?;
    let x = sfx::make(s.id).unwrap_or_default();
    pn_audio::offline::write_wav(&f, sfx::RATE, 2, 24, x.as_flattened())?;
    Ok(f)
}
/// The same for a rehearsal, after which the library is as it was: one that is not there is made among what goes by itself.
pub fn own_for_now(s: &sfx::Sound) -> Result<PathBuf> {
    let f = own_file(s);
    if f.is_file() {
        return Ok(f);
    }
    let d = std::env::temp_dir().join(format!("pounce-sounds-{}", std::process::id()));
    pn_base::ground::folder(&d)?;
    let t = d.join(format!("{} {}.wav", s.en, s.zh));
    if !t.is_file() {
        pn_audio::offline::write_wav(&t, sfx::RATE, 2, 24, sfx::make(s.id).unwrap_or_default().as_flattened())?;
    }
    Ok(t)
}
/// They are in the library from the start. Whoever takes their folder out of it does not get it again.
pub fn with_own() -> Result<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    if library().own >= OWN {
        return Ok(());
    }
    for s in sfx::SOUNDS {
        own_ready(s)?;
    }
    index(&[own_dir().to_string_lossy().into_owned()], &|_| {}, &|| false)?;
    edit(|l| {
        l.own = OWN;
        Ok(())
    })
}
/// They were put into it already.
pub fn has_own() -> bool {
    library().own >= OWN
}
pub fn is_sound(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["wav", "wave", "bwf", "aif", "aiff", "aifc", "caf", "flac", "mp3", "m4a", "aac", "ogg", "oga", "opus", "ac3", "eac3", "ec3", "au", "m4b"].contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}
fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32, cancelled: &dyn Fn() -> bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if cancelled() || out.len() > 500_000 {
            return;
        }
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() && depth < 24 => walk(&p, out, depth + 1, cancelled),
            Ok(t) if t.is_file() && is_sound(&p) => out.push(p),
            _ => {}
        }
    }
}
/// Looks through folders (and everything below them); unchanged files are not opened again. Tags stay. Without `roots` it is every folder of the library: one
/// that is not there now keeps no other from being looked through.
pub fn index(roots: &[String], progress: &(dyn Fn(f64) + Sync), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Report> {
    let old = library();
    let every = roots.is_empty();
    let mut roots: Vec<PathBuf> = if every { old.roots.iter().map(PathBuf::from).collect() } else { roots.iter().map(|r| abs_path(r)).collect() };
    ensure!(!roots.is_empty(), "no folder is indexed yet; give paths");
    let away: Vec<String> = match every && roots.iter().any(|r| r.is_dir()) {
        true => roots.extract_if(.., |r| !r.is_dir()).map(|r| r.to_string_lossy().into_owned()).collect(),
        false => vec![],
    };
    for r in &roots {
        ensure!(r.is_dir(), "{} is no folder", r.display());
    }
    let mut files: Vec<(PathBuf, PathBuf)> = vec![];
    for r in &roots {
        let mut v = vec![];
        walk(r, &mut v, 0, cancelled);
        files.extend(v.into_iter().map(|f| (r.clone(), f)));
    }
    ensure!(!cancelled(), "cancelled");
    files.sort();
    files.dedup_by(|a, b| a.1 == b.1);
    let known: BTreeMap<&str, &SoundFile> = old.sounds.iter().map(|s| (s.path.as_str(), s)).collect();
    // (a hundred thousand files are not read for this; whatever is done to one changes its mark)
    let stamp = |f: &Path| {
        let m = std::fs::metadata(f).ok()?;
        Some((m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64), pn_media::mark(f)?))
    };
    let (mut same, mut todo) = (vec![], vec![]);
    for (root, f) in files {
        let path = f.to_string_lossy().into_owned();
        match (known.get(path.as_str()), stamp(&f)) {
            (Some(k), Some(s)) if (k.size, k.mtime_ns, k.mark) == s => same.push((**k).clone()),
            (_, Some(s)) => todo.push((root, f, s)),
            (_, None) => {}
        }
    }
    let mut rep = Report { found: same.len() + todo.len(), away, ..Default::default() };
    // opened side by side
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Mutex<Vec<(PathBuf, Result<SoundFile>)>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..4.min(todo.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((root, f, st)) = todo.get(i) else { return };
                    if cancelled() {
                        return;
                    }
                    let r = look(root, f, *st);
                    done.lock().push((f.clone(), r));
                    progress((i + 1) as f64 / todo.len() as f64);
                }
            });
        }
    });
    ensure!(!cancelled(), "cancelled; the library is as it was");
    let mut new = vec![];
    for (f, r) in done.into_inner() {
        match r {
            Ok(s) => new.push(s),
            Err(e) => rep.failed.push((f.to_string_lossy().into_owned(), format!("{e:#}"))),
        }
    }
    edit(|l| {
        let inside = |p: &str| roots.iter().any(|r| Path::new(p).starts_with(r));
        let before: BTreeMap<String, SoundFile> = l.sounds.iter().map(|s| (s.path.clone(), s.clone())).collect();
        l.sounds.retain(|s| !inside(&s.path));
        for mut s in new {
            if let Some(o) = before.get(&s.path) {
                rep.updated += 1;
                (s.tags, s.favourite) = (o.tags.clone(), o.favourite);
            } else {
                rep.added += 1;
            }
            l.sounds.push(s);
        }
        // (with what a person said of them while they were looked at)
        l.sounds.extend(same.iter().map(|s| before.get(&s.path).unwrap_or(s).clone()));
        let now: BTreeSet<&str> = l.sounds.iter().map(|s| s.path.as_str()).collect();
        rep.gone = before.keys().filter(|p| inside(p) && !now.contains(p.as_str())).count();
        l.sounds.sort_by(|a, b| a.path.cmp(&b.path));
        for r in &roots {
            let r = r.to_string_lossy().into_owned();
            if !l.roots.iter().any(|x| Path::new(&r).starts_with(x)) {
                l.roots.retain(|x| !Path::new(x).starts_with(&r));
                l.roots.push(r);
            }
        }
        Ok(())
    })?;
    rep.failed.sort();
    Ok(rep)
}
fn look(root: &Path, f: &Path, st: (u64, i64, u64)) -> Result<SoundFile> {
    let m = crate::import::item(f)?;
    let a = m.info.audio.first().context("no sound in it")?;
    let mut text: Vec<String> = riff_text(f);
    for k in ["title", "artist", "album", "genre", "comment", "description", "keywords"] {
        text.extend(m.info.meta.get(k).cloned());
    }
    let folder = f.parent().and_then(|p| p.strip_prefix(root).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(SoundFile {
        path: m.path.clone(),
        name: f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        folder,
        seconds: a.duration.max(m.info.duration).secs(),
        rate: a.sample_rate,
        channels: a.channels,
        size: st.0,
        mtime_ns: st.1,
        mark: st.2,
        text: text.join(" · ").chars().take(500).collect(),
        tags: vec![],
        favourite: false,
    })
}
/// Description of a WAV file: the broadcast extension, the INFO list, the words in iXML.
fn riff_text(f: &Path) -> Vec<String> {
    let go = || -> Option<Vec<String>> {
        let mut f = pn_base::bounded::open(f).ok()?.0;
        let mut h = [0u8; 12];
        f.read_exact(&mut h).ok()?;
        if !matches!(&h[..4], b"RIFF" | b"RF64") || &h[8..] != b"WAVE" {
            return None;
        }
        let mut out = vec![];
        for _ in 0..64 {
            let mut c = [0u8; 8];
            if f.read_exact(&mut c).is_err() {
                break;
            }
            let n = u32::from_le_bytes([c[4], c[5], c[6], c[7]]) as u64;
            let words = matches!(&c[..4], b"bext" | b"LIST" | b"iXML");
            if !words {
                f.seek(SeekFrom::Current((n + (n & 1)) as i64)).ok()?;
                continue;
            }
            let mut b = vec![0u8; n.min(1 << 16) as usize];
            f.read_exact(&mut b).ok()?;
            f.seek(SeekFrom::Current((n - b.len() as u64 + (n & 1)) as i64)).ok()?;
            let clean = |b: &[u8]| String::from_utf8_lossy(b).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
            match &c[..4] {
                b"bext" => out.push(clean(b.get(..256.min(b.len()))?)),
                b"LIST" if b.starts_with(b"INFO") => {
                    let mut at = 4;
                    while at + 8 <= b.len() {
                        let k = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
                        let end = (at + 8).saturating_add(k).min(b.len());
                        if matches!(&b[at..at + 4], b"INAM" | b"ICMT" | b"IKEY" | b"ISBJ" | b"IGNR") {
                            out.push(clean(&b[at + 8..end]));
                        }
                        at = end + (k & 1);
                    }
                }
                _ => {
                    let x = String::from_utf8_lossy(&b).into_owned();
                    for tag in ["FXNAME", "CATEGORY", "SUBCATEGORY", "KEYWORDS", "NOTE", "SCENE"] {
                        let v = x.split_once(&format!("<{tag}>")).and_then(|y| y.1.split_once(&format!("</{tag}>"))).map(|y| y.0.trim().to_string());
                        out.extend(v.filter(|v| !v.is_empty()));
                    }
                }
            }
        }
        out.retain(|s| !s.is_empty());
        Some(out)
    };
    go().unwrap_or_default()
}

// ------------------------------------------------------------------ search
/// Words of everyday sounds in both languages: either finds the other.
const WORDS: &[(&str, &[&str])] = &[
    ("门", &["door"]), ("脚步", &["footstep", "footsteps", "walk"]), ("雨", &["rain"]), ("风", &["wind"]), ("雷", &["thunder"]), ("水", &["water"]), ("海", &["sea", "ocean", "wave"]),
    ("鸟", &["bird"]), ("狗", &["dog"]), ("猫", &["cat"]), ("车", &["car", "vehicle"]), ("飞机", &["plane", "aircraft", "jet"]), ("火车", &["train"]), ("城市", &["city", "urban"]), ("街", &["street"]),
    ("人群", &["crowd", "walla"]), ("掌声", &["applause", "clap"]), ("笑", &["laugh"]), ("尖叫", &["scream"]), ("爆炸", &["explosion", "boom"]), ("枪", &["gun", "shot"]), ("撞击", &["impact", "hit"]),
    ("转场", &["transition", "whoosh", "swoosh"]), ("嗖", &["whoosh", "swoosh", "swish"]), ("按钮", &["button", "click", "ui"]), ("点击", &["click", "tap"]), ("键盘", &["keyboard", "typing"]), ("电话", &["phone", "ring"]),
    ("铃", &["bell", "ring"]), ("钟", &["clock", "bell"]), ("玻璃", &["glass"]), ("木", &["wood"]), ("金属", &["metal"]), ("纸", &["paper"]), ("布", &["cloth"]), ("火", &["fire", "flame"]),
    ("森林", &["forest"]), ("夜", &["night"]), ("虫", &["insect", "cricket"]), ("环境", &["ambience", "ambient", "atmos"]), ("音乐", &["music"]), ("鼓", &["drum"]), ("钢琴", &["piano"]), ("吉他", &["guitar"]),
    ("上升", &["riser", "rise", "build"]), ("低音", &["bass", "sub"]), ("机器", &["machine", "engine"]), ("快门", &["shutter", "camera"]), ("心跳", &["heartbeat"]), ("呼吸", &["breath"]),
];
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub text: String,
    pub longer: Option<f64>,
    pub shorter: Option<f64>,
    pub channels: Option<u32>,
    pub favourite: bool,
    pub folder: String,
}
fn tokens(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if !c.is_alphanumeric() || prev_lower && c.is_uppercase() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
        if c.is_alphanumeric() {
            cur.extend(c.to_lowercase());
        }
        prev_lower = c.is_lowercase();
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
/// What a word may be called.
fn meanings(w: &str) -> Vec<String> {
    let mut v = vec![w.to_string()];
    for (zh, en) in WORDS {
        if w.contains(zh) {
            v.extend(en.iter().map(|s| s.to_string()));
        }
        if en.contains(&w) {
            v.push(zh.to_string());
        }
    }
    v
}
/// Sounds in which every word is found, best first: in the name and tags before folders before descriptions.
pub fn search(l: &Library, q: &Query) -> Vec<SoundFile> {
    let words: Vec<Vec<String>> = q.text.split_whitespace().map(|w| meanings(&w.to_lowercase())).collect();
    let mut hits: Vec<(u32, &SoundFile)> = vec![];
    for s in &l.sounds {
        let fits = q.longer.is_none_or(|x| s.seconds >= x) && q.shorter.is_none_or(|x| s.seconds <= x) && q.channels.is_none_or(|c| s.channels == c) && (!q.favourite || s.favourite) && s.folder.starts_with(&q.folder);
        if !fits {
            continue;
        }
        let (name, low) = (tokens(&s.name), s.name.to_lowercase());
        let (folder, text) = (s.folder.to_lowercase(), s.text.to_lowercase());
        let mut score = 0;
        let all = words.iter().all(|ways| {
            let best = ways
                .iter()
                .map(|w| {
                    if name.iter().any(|t| t == w) || s.tags.iter().any(|t| t.to_lowercase() == *w) {
                        8
                    } else if name.iter().any(|t| t.starts_with(w.as_str())) {
                        6
                    } else if low.contains(w.as_str()) || s.tags.iter().any(|t| t.to_lowercase().contains(w.as_str())) {
                        4
                    } else if folder.contains(w.as_str()) {
                        3
                    } else if text.contains(w.as_str()) {
                        1
                    } else {
                        0
                    }
                })
                .max()
                .unwrap_or(0);
            score += best;
            best > 0
        });
        if all {
            hits.push((score + s.favourite as u32, s));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| crate::files::natural_cmp(&a.1.name, &b.1.name)).then_with(|| a.1.path.cmp(&b.1.path)));
    hits.into_iter().map(|h| h.1.clone()).collect()
}
/// Adds and removes tags, sets the favourite mark; returns how many sounds were changed.
pub fn tag(paths: &[String], add: &[String], remove: &[String], favourite: Option<bool>) -> Result<usize> {
    edit(|l| {
        let mut n = 0;
        for p in paths {
            let s = l.sounds.iter_mut().find(|s| s.path == *p).with_context(|| format!("{p} is not in the sound library"))?;
            s.tags.retain(|t| !remove.contains(t));
            for t in add.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
                if !s.tags.iter().any(|x| x == t) {
                    s.tags.push(t.into());
                }
            }
            if let Some(f) = favourite {
                s.favourite = f;
            }
            n += 1;
        }
        Ok(n)
    })
}
/// Takes a folder out of the library (the files stay).
pub fn forget(root: &str) -> Result<usize> {
    edit(|l| {
        ensure!(l.roots.iter().any(|r| r == root), "'{root}' is not an indexed folder. Indexed: {}", l.roots.join(", "));
        l.roots.retain(|r| r != root);
        let n = l.sounds.len();
        l.sounds.retain(|s| !Path::new(&s.path).starts_with(root));
        Ok(n - l.sounds.len())
    })
}
/// Seconds from the start to the loudest moment.
pub fn loudest(x: &[f32], channels: usize, rate: u32) -> f64 {
    let (mut best, mut at) = (0.0f32, 0);
    for (i, f) in x.chunks_exact(channels.max(1)).enumerate() {
        let v = f.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if v > best {
            (best, at) = (v, i);
        }
    }
    at as f64 / rate as f64
}
#[cfg(test)]
mod tests {
    use super::*;
    fn s(path: &str, folder: &str, text: &str, secs: f64) -> SoundFile {
        let name = Path::new(path).file_stem().unwrap().to_string_lossy().into_owned();
        SoundFile { path: path.into(), name, folder: folder.into(), text: text.into(), seconds: secs, channels: 2, rate: 48000, ..Default::default() }
    }
    #[test]
    fn search_finds_by_every_word_and_in_both_languages() {
        let mut l = Library {
            sounds: vec![s("/a/WoodDoor_Close01.wav", "Doors/Wood", "", 1.2), s("/a/amb_rain_city.wav", "Ambience", "heavy rain on a tin roof", 60.0), s("/a/Whoosh Fast.wav", "Transitions", "", 0.6), s("/a/hit.wav", "Doors", "car door slam", 0.8)],
            ..Default::default()
        };
        let names = |l: &Library, t: &str| search(l, &Query { text: t.into(), ..Default::default() }).iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&l, "door"), ["WoodDoor_Close01", "hit"]);
        assert_eq!(names(&l, "门 wood"), ["WoodDoor_Close01"]);
        assert_eq!(names(&l, "转场"), ["Whoosh Fast"]);
        assert_eq!(names(&l, "雨 roof"), ["amb_rain_city"]);
        assert!(names(&l, "door rain").is_empty() && names(&l, "").len() == 4);
        assert_eq!(search(&l, &Query { shorter: Some(1.0), ..Default::default() }).len(), 2);
        l.sounds[3].tags.push("slam".into());
        assert_eq!(names(&l, "slam"), ["hit"]);
        assert_eq!(tokens("WoodDoor_Close01 x"), ["wood", "door", "close01", "x"]);
    }
    #[test]
    fn folders_are_indexed_once_and_tags_stay() {
        let d = std::env::temp_dir().join(format!("pn-sounds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Doors")).unwrap();
        let wav = |p: &Path, n: usize| drop(pn_audio::offline::write_wav(p, 48000, 1, 16, &vec![0.1; n]).unwrap());
        wav(&d.join("Doors/Door Slam.wav"), 24000);
        wav(&d.join("rain.wav"), 48000);
        std::fs::write(d.join("broken.wav"), b"RIFFxxxxWAVE").unwrap();
        std::fs::write(d.join("notes.txt"), b"x").unwrap();
        let root = d.to_string_lossy().into_owned();
        let r = index(std::slice::from_ref(&root), &|_| {}, &|| false).unwrap();
        assert!(r.added == 2 && r.failed.len() == 1 && r.gone == 0, "{r:?}");
        let mine = |t: &str| search(&library(), &Query { text: t.into(), ..Default::default() }).into_iter().filter(|s| s.path.starts_with(&root)).collect::<Vec<_>>();
        assert!(mine("slam").len() == 1 && mine("slam")[0].folder == "Doors" && (mine("slam")[0].seconds - 0.5).abs() < 0.01);
        tag(&[mine("slam")[0].path.clone()], &["heavy".into()], &[], Some(true)).unwrap();
        // the second look opens only what changed, notices what is gone and keeps what the person wrote
        std::fs::remove_file(d.join("rain.wav")).unwrap();
        wav(&d.join("Doors/Door Open.wav"), 9600);
        let r = index(std::slice::from_ref(&root), &|_| {}, &|| false).unwrap();
        assert!((r.added, r.updated, r.gone) == (1, 0, 1), "{r:?}");
        assert!(mine("heavy").len() == 1 && mine("heavy")[0].favourite);
        // all of them, while the disk of one is away: the other is looked through, and what lies on the disk stays
        let disk = std::env::temp_dir().join(format!("pn-sounds-disk-{}", std::process::id()));
        std::fs::create_dir_all(&disk).unwrap();
        wav(&disk.join("gong.wav"), 4800);
        let there = disk.canonicalize().unwrap().to_string_lossy().into_owned();
        index(std::slice::from_ref(&there), &|_| {}, &|| false).unwrap();
        let held = disk.with_extension("away");
        std::fs::rename(&disk, &held).unwrap();
        wav(&d.join("wind.wav"), 4800);
        let r = index(&[], &|_| {}, &|| false).unwrap();
        // (there is one library in a process: other tests have folders in it, some of them gone with their homes)
        assert!(r.away.contains(&there) && !r.away.contains(&root), "{r:?}");
        assert!(mine("wind").len() == 1 && library().sounds.iter().any(|s| s.path.starts_with(&there)));
        // asked for by its name it is refused, as ever
        assert!(index(std::slice::from_ref(&there), &|_| {}, &|| false).is_err());
        assert_eq!(forget(&there).unwrap(), 1);
        std::fs::remove_dir_all(&held).unwrap();
        std::fs::remove_file(d.join("wind.wav")).unwrap();
        index(std::slice::from_ref(&root), &|_| {}, &|| false).unwrap();
        // cancelled: nothing changes
        let before = library();
        assert!(index(std::slice::from_ref(&root), &|_| {}, &|| true).is_err());
        assert_eq!(before, library());
        assert_eq!(forget(&library().roots.iter().find(|r| **r == root).unwrap().clone()).unwrap(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn the_loudest_moment() {
        let mut x = vec![0.01f32; 2000];
        x[2 * 480 + 1] = -0.9;
        assert!((loudest(&x, 2, 48000) - 0.01).abs() < 1e-9);
    }
}
