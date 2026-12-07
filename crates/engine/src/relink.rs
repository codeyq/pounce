//! Finding the files of offline media: the same path on another volume, beside other media of the project, in folders the user names.
use crate::files::volumes;
use crate::walk::{Limits, Missed, Walk};
use pn_base::*;
use pn_model::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// What speaks for a file.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// The name agrees, the content is another one: cameras use their names again.
    #[default]
    OtherContent,
    /// Only the name agrees; nothing is known about the content that was there.
    Name,
    /// Another content, or none that is known, recorded at the same time: first timecode, rate and length agree (a copy in another codec).
    Timecode,
    /// Name and size agree; the item is from a time before contents were remembered.
    Size,
    /// The content is the one that was imported, whatever the file is called.
    Content,
}
/// A file that may be an offline media item.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Candidate {
    pub id: Id,
    pub path: String,
    /// 1 = certain; lower = less.
    pub score: f32,
    pub evidence: Evidence,
}
impl Candidate {
    /// May be taken without asking.
    pub fn sure(&self) -> bool {
        self.evidence >= Evidence::Size
    }
}
/// What a file is to an item, read from the file.
pub fn evidence(m: &MediaItem, path: &Path) -> Evidence {
    if let Pictures::Run { first, frames, .. } = m.pictures() {
        // the pictures with its numbers
        let any = numbering(m, path).filter(|(n, like)| *like || (first..first + frames as i64).any(|k| n.has(k)));
        return match any.map(|(n, _)| pn_media::same_members(&n.path(first), m.imported())) {
            Some(Some(true)) => Evidence::Content,
            Some(None) => Evidence::Name,
            _ => Evidence::OtherContent,
        };
    }
    let size = std::fs::metadata(path).map(|x| x.len()).unwrap_or(0);
    // (what lies under its path now may be another recording)
    let m = m.imported();
    let same = size > 0 && size == m.file_size;
    let e = match m.fingerprint {
        0 if same => return Evidence::Size,
        0 => Evidence::Name,
        // the fingerprint has the size in it
        f if same && pn_media::fingerprint(path).is_ok_and(|x| x == f) => return Evidence::Content,
        _ => Evidence::OtherContent,
    };
    if timed(m).is_some() && facts(path).is_some_and(|i| same_time(m, &i)) { Evidence::Timecode } else { e }
}
fn facts(path: &Path) -> Option<MediaInfo> {
    pn_gpu::autorelease(|| pn_media::probe(path)).ok()
}
/// First timecode in frames, and the frames that a second of it counts. A clock that begins at 0 says nothing: every recorder's does.
fn timed(i: &MediaInfo) -> Option<(i64, i64)> {
    let r = i.tc_rate.or(i.video.first().map(|v| v.rate)).filter(|r| r.num > 0 && r.den > 0)?;
    i.start_tc.filter(|t| *t != 0).map(|t| (t, r.nominal() as i64))
}
/// Recorded at the same time, as far as the files tell: the first timecode, the rate, the length to a frame, and the reel where both have one.
pub fn same_time(a: &MediaInfo, b: &MediaInfo) -> bool {
    let reels = a.reel.is_empty() || b.reel.is_empty() || a.reel.eq_ignore_ascii_case(&b.reel);
    let frame = |i: &MediaInfo| i.video.first().map_or(Time::SECOND / 24, |v| v.rate.from_frame(1));
    let rate = |i: &MediaInfo| i.video.first().map(|v| v.rate);
    timed(a).is_some_and(|x| timed(b) == Some(x)) && rate(a) == rate(b) && reels && (a.duration - b.duration).abs() <= frame(a)
}
pub fn offline(p: &Project) -> Vec<Id> {
    p.media.values().filter(|m| !m.lies_there()).map(|m| m.id).collect()
}
/// Folders worth looking in without being asked: around the media that is still there, around the project, the same path on other volumes.
pub fn likely_folders(p: &Project, missing: &[Id]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    let mut add = |d: PathBuf| {
        if d.components().count() > 2 && d.is_dir() && !v.contains(&d) {
            v.push(d)
        }
    };
    let vols: Vec<String> = volumes().into_iter().filter(|x| x.path != "/").map(|x| x.path).collect();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    for id in missing {
        let Some(m) = p.media.get(id) else { continue };
        let Some(dir) = Path::new(&m.path).parent() else { continue };
        if !seen.insert(dir.to_path_buf()) {
            continue;
        }
        // the folder may have been renamed or moved up or down: look from its nearest existing ancestor
        if let Some(a) = dir.ancestors().find(|a| a.is_dir()) {
            add(a.to_path_buf());
        }
        // another disk with the same folders
        if let Some(rest) = dir.to_str().and_then(|s| s.strip_prefix("/Volumes/")).and_then(|s| s.split_once('/')) {
            for x in &vols {
                add(Path::new(x).join(rest.1));
            }
        }
    }
    for m in p.media.values().filter(|m| !missing.contains(&m.id)) {
        if let Some(d) = Path::new(&m.path).parent() {
            if seen.insert(d.to_path_buf()) {
                add(d.to_path_buf());
            }
        }
        if seen.len() > 200 {
            break;
        }
    }
    if let Some(d) = Path::new(&p.path).parent() {
        add(d.to_path_buf());
    }
    v
}
/// Looks through folders for the files of these items: by name (any case), and by content when somebody renamed them. Best match first for every
/// item; and what could not be looked into. `timecode`: every media file is opened, and one of another name that was recorded at the same time
/// counts too.
pub fn search(p: &Project, missing: &[Id], folders: &[PathBuf], timecode: bool, cancelled: &dyn Fn() -> bool, progress: &dyn Fn(usize)) -> (Vec<Candidate>, Vec<Missed>) {
    let mut names: HashMap<String, Vec<Id>> = HashMap::new();
    let mut sizes: HashMap<u64, Vec<Id>> = HashMap::new();
    for m in missing.iter().filter_map(|i| p.media.get(i)) {
        // (one that only a document named has no place, and the name that it had there)
        let called = if m.path.is_empty() { &m.name } else { &m.path };
        names.entry(sys::nfc(file_name(called)).to_lowercase()).or_default().push(m.id);
        if m.imported().fingerprint != 0 && m.imported().file_size > 0 {
            sizes.entry(m.imported().file_size).or_default().push(m.id);
        }
    }
    // what has a timecode to go by
    let mut clocks: HashMap<(i64, i64), Vec<Id>> = HashMap::new();
    for m in missing.iter().filter_map(|i| p.media.get(i)).filter(|_| timecode) {
        if let Some(t) = timed(&m.info) {
            clocks.entry(t).or_default().push(m.id);
        }
    }
    let mut hits: BTreeMap<Id, Vec<Candidate>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut n = 0;
    let mut w = Walk::default();
    for d in folders {
        if cancelled() {
            break;
        }
        w.look(d, Limits { depth: 24, files: 500_000 }, &|_| true, cancelled);
        for f in std::mem::take(&mut w.found) {
            if cancelled() {
                break;
            }
            n += 1;
            if n % 1000 == 0 {
                progress(n);
            }
            if !seen.insert(f.id) {
                continue;
            }
            let name = f.path.file_name().map(|x| sys::nfc(&x.to_string_lossy()).to_lowercase()).unwrap_or_default();
            let mut ids: Vec<(Id, bool)> = names.get(&name).into_iter().flatten().map(|i| (*i, true)).collect();
            let by_size = sizes.get(&f.size).into_iter().flatten().filter(|i| !ids.iter().any(|x| x.0 == **i)).map(|i| (*i, false)).collect::<Vec<_>>();
            ids.extend(by_size);
            if !clocks.is_empty() && crate::import::importable(&f.path) {
                if let Some(i) = facts(&f.path) {
                    let same = timed(&i).and_then(|t| clocks.get(&t)).into_iter().flatten();
                    let same = same.filter(|id| !ids.iter().any(|x| x.0 == **id) && p.media.get(id).is_some_and(|m| same_time(&m.info, &i)));
                    for id in same {
                        hits.entry(*id).or_default().push(Candidate { id: *id, path: f.path.to_string_lossy().into_owned(), score: 0.7, evidence: Evidence::Timecode });
                    }
                }
            }
            for (id, named) in ids {
                let Some(m) = p.media.get(&id) else { continue };
                let e = evidence(m, &f.path);
                if !named && e != Evidence::Content && !(timecode && e == Evidence::Timecode) {
                    continue;
                }
                // folders in common are evidence when several cards have the same clip names
                let common = common_tail(Path::new(&m.path), &f.path);
                let base = match e {
                    Evidence::Content => 1.0,
                    Evidence::Size => 0.9,
                    Evidence::Timecode => 0.8,
                    Evidence::Name => 0.5,
                    Evidence::OtherContent => 0.2,
                };
                hits.entry(id).or_default().push(Candidate { id, path: f.path.to_string_lossy().into_owned(), score: base - 0.05 / (1.0 + common as f32), evidence: e });
            }
        }
    }
    let missed = w.missed;
    let mut out = vec![];
    for (_, mut v) in hits {
        v.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.path.cmp(&b.path)));
        v.truncate(5);
        out.extend(v);
    }
    (out, missed)
}
/// The pictures that an item which is a sequence would have with this file among them. Of the sequence that it is they keep their places: what was the
/// fifth stays the fifth, whether those before it are there or not, and those that lie before its first one are none of it. Of another one: those that are
/// numbered on around it.
fn sequence(m: &MediaItem, path: &Path) -> Option<Pictures> {
    let Pictures::Run { first: was, frames, rate, shape } = m.pictures() else { return None };
    let (n, like) = numbering(m, path)?;
    let all = n.members();
    let own = was..was + frames as i64;
    let named = numbered::Numbered::of(path).filter(|_| path.exists()).map(|x| x.1);
    let here: Vec<i64> = all.iter().copied().filter(|k| own.contains(k)).collect();
    // (a file of another stretch of these numbers names that one)
    if let Some(end) = here.last().filter(|_| like) {
        let last = numbered::around(&all, *end, crate::numbers::HOLE).last().copied().unwrap_or(*end);
        if named.is_none_or(|k| k <= last && (k >= was || numbered::around(&all, k, crate::numbers::HOLE).iter().any(|k| own.contains(k)))) {
            return Some(Pictures::Run { first: was, frames: u32::try_from(last - was + 1).ok()?, rate, shape });
        }
    }
    let run = named.map_or(&all[..], |k| numbered::around(&all, k, crate::numbers::HOLE));
    let (first, last) = (*run.first()?, *run.last()?);
    // a rate that the files do not say is the one that was chosen
    Some(Pictures::run(first, u32::try_from(last - first + 1).ok()?).at_rate(rate.filter(|_| !pn_media::is_film(path))))
}
/// How the files around a path are numbered; with `true` as the pictures of an item are, and some of those are among them.
fn numbering(m: &MediaItem, path: &Path) -> Option<(numbered::Numbered, bool)> {
    let n = numbered::Numbered::any(path)?;
    let own = numbered::Numbered::any(Path::new(&m.path))?;
    // (a name by itself does not say whether 10 is the second of 9 and 10, or the tenth of 01 and so on)
    let here = numbered::Numbered { digits: own.digits, ..n.clone() };
    let there = |r: std::ops::Range<i64>| r.into_iter().any(|k| here.has(k));
    let like = (&own.prefix, &own.ext) == (&n.prefix, &n.ext) && matches!(m.pictures(), Pictures::Run { first, frames, .. } if there(first..first + frames as i64));
    Some(if like { (here, true) } else { (n, false) })
}
/// Pictures that are numbered on before the first of a sequence: no part of it.
pub fn before(m: &MediaItem) -> Vec<String> {
    let Pictures::Run { first, .. } = m.pictures() else { return vec![] };
    let Some(n) = numbered::Numbered::any(Path::new(&m.path)) else { return vec![] };
    (0..first).rev().take_while(|k| n.has(*k)).map(|k| n.name(k)).collect()
}
/// The files of an item that is a sequence, those that are there; of any other none.
pub fn pictures_of(m: &MediaItem) -> Vec<PathBuf> {
    let Pictures::Run { first, frames, .. } = m.pictures() else { return vec![] };
    let Some(n) = numbered::Numbered::any(Path::new(&m.path)) else { return vec![] };
    (first..first + frames as i64).filter(|k| n.has(*k)).map(|k| n.path(k)).collect()
}
/// The path under which an item that is read so is known.
pub fn path_of(m: &MediaItem, how: Pictures, path: &Path) -> PathBuf {
    match (how, numbering(m, path)) {
        (Pictures::Run { first, .. }, Some((n, _))) => n.path(first),
        _ => path.to_path_buf(),
    }
}
/// How an item reads a file that is linked to it: a sequence the one that the file is part of, a still the file.
pub fn read_as(m: &MediaItem, path: &Path) -> Pictures {
    match m.pictures() {
        Pictures::Run { .. } if pn_media::is_image(path) => sequence(m, path).unwrap_or_default(),
        Pictures::One if pn_media::is_image(path) => Pictures::One,
        _ => Pictures::Auto,
    }
}
/// The facts of an item that a file takes the place of. The same content keeps what was found out about it; another content is another recording:
/// length, rate, size, colour and sound are its own.
pub fn linked(m: &MediaItem, path: &Path, how: Pictures, e: Evidence) -> Result<MediaInfo> {
    let new = pn_gpu::autorelease(|| crate::import::facts_as(m, path, how))?;
    if e == Evidence::Content {
        let keep = m.imported();
        // what the camera wrote beside the clip may not have come along
        let color = if keep.color_confidence > new.color_confidence { keep } else { &new };
        let (color_space, color_reason, color_confidence, range_hint) = (color.color_space.clone(), color.color_reason.clone(), color.color_confidence, color.range_hint);
        let mut meta = keep.meta.clone();
        meta.retain(|k, _| !k.starts_with("sequence."));
        meta.extend(new.meta.clone());
        return Ok(MediaInfo { color_space, color_reason, color_confidence, range_hint, meta, ..new });
    }
    Ok(new)
}
/// What is different between two recordings, in words.
pub fn differences(a: &MediaInfo, b: &MediaInfo) -> Vec<String> {
    let mut v = vec![];
    if (a.duration - b.duration).abs().0 > FLICKS / 10 {
        v.push(format!("{:.1} s instead of {:.1} s long", b.duration.secs(), a.duration.secs()));
    }
    let size = |i: &MediaInfo| i.video.first().map(|v| (v.width, v.height));
    if size(a) != size(b) {
        let t = |s: Option<(u32, u32)>| s.map_or("no picture".to_string(), |s| format!("{} × {}", s.0, s.1));
        v.push(format!("{} instead of {}", t(size(b)), t(size(a))));
    }
    let rate = |i: &MediaInfo| i.video.first().map(|v| v.rate.to_string());
    if rate(a) != rate(b) {
        v.push(format!("{} instead of {} frames per second", rate(b).unwrap_or_default(), rate(a).unwrap_or_default()));
    }
    let sound = |i: &MediaInfo| i.audio.iter().map(|x| x.channels).sum::<u32>();
    if sound(a) != sound(b) {
        v.push(format!("{} instead of {} channels of sound", sound(b), sound(a)));
    }
    if a.color_space != b.color_space {
        v.push(format!("{} instead of {}", b.color_space, a.color_space));
    }
    v
}
fn common_tail(a: &Path, b: &Path) -> usize {
    a.components().rev().zip(b.components().rev()).take_while(|(x, y)| x == y).count()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::{close, tmp};
    fn file(p: PathBuf, n: usize, seed: u8) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect::<Vec<u8>>()).unwrap();
        p
    }
    fn item(p: &mut Project, gone: &str, like: &Path) -> Id {
        let mut m = MediaItem { path: gone.into(), ..Default::default() };
        m.info.file_size = std::fs::metadata(like).unwrap().len();
        m.info.fingerprint = pn_media::fingerprint(like).unwrap();
        p.add_media(m)
    }
    /// B-20: cameras use their names again, recorders write files of one size; the content decides.
    #[test]
    fn the_content_decides() {
        let d = tmp("relink-content");
        let right = file(d.join("Card C/C0001.MP4"), 300_000, 7);
        file(d.join("Card A/C0001.MP4"), 300_000, 1);
        file(d.join("Card B/c0001.mp4"), 1000, 2);
        let mut p = Project::default();
        let id = item(&mut p, "/Volumes/Gone/Card A/C0001.MP4", &right);
        assert_eq!(offline(&p), [id]);
        let (c, missed) = search(&p, &[id], &[d.clone()], false, &|| false, &|_| {});
        assert!(missed.is_empty());
        assert_eq!(c.iter().map(|c| c.evidence).collect::<Vec<_>>(), [Evidence::Content, Evidence::OtherContent, Evidence::OtherContent], "{c:?}");
        assert!(c[0].path.ends_with("Card C/C0001.MP4") && c[0].sure() && !c[1].sure(), "{c:?}");
        // renamed by somebody: found by what it is
        std::fs::rename(&right, d.join("Card C/sunrise take 2.MP4")).unwrap();
        let (c, _) = search(&p, &[id], &[d.clone()], false, &|| false, &|_| {});
        assert!(c[0].path.ends_with("sunrise take 2.MP4") && c[0].evidence == Evidence::Content, "{c:?}");
        // an item from before contents were remembered
        p.media_mut(id).unwrap().info.fingerprint = 0;
        let (c, _) = search(&p, &[id], &[d.clone()], false, &|| false, &|_| {});
        assert_eq!(c.iter().map(|c| c.evidence).collect::<Vec<_>>(), [Evidence::Size, Evidence::Name], "{c:?}");
    }
    /// B-4, B-26 for the search: circles are walked once, what cannot be read is told.
    #[test]
    fn circles_and_closed_folders() {
        let d = tmp("relink-closed");
        let right = file(d.join("a/C0001.MP4"), 1000, 7);
        let mut p = Project::default();
        let id = item(&mut p, "/gone/C0001.MP4", &right);
        std::os::unix::fs::symlink(&d, d.join("a/up")).unwrap();
        file(d.join("closed/C0001.MP4"), 1000, 7);
        close(&d.join("closed"));
        let (c, missed) = search(&p, &[id], &[d.clone(), d.join("a")], false, &|| false, &|_| {});
        assert_eq!((c.len(), missed.len()), (1, 1), "{c:?} {missed:?}");
        assert!(missed[0].0.ends_with("closed"));
        let _ = tmp("relink-closed");
    }
    /// What is recorded at the same time: every part of it, and no clock that only says 0.
    #[test]
    fn the_same_time_is_timecode_rate_length_and_reel() {
        let rate = FrameRate::new(25, 1);
        let one = |tc: Option<i64>, frames: i64, reel: &str| {
            let d = rate.from_frame(frames);
            MediaInfo { duration: d, start_tc: tc, tc_rate: Some(rate), reel: reel.into(), video: vec![VideoStream { rate, duration: d, frames, ..Default::default() }], ..Default::default() }
        };
        let a = one(Some(90_000), 50, "A001");
        assert!(same_time(&a, &a.clone()) && same_time(&a, &one(Some(90_000), 50, "")) && same_time(&a, &one(Some(90_000), 51, "a001")), "to a frame, whatever the capitals");
        for (b, why) in [
            (one(Some(90_001), 50, "A001"), "another frame"),
            (one(None, 50, "A001"), "no timecode"),
            (one(Some(90_000), 52, "A001"), "another length"),
            (one(Some(90_000), 50, "B001"), "another reel"),
            (MediaInfo { tc_rate: Some(FrameRate::new(24, 1)), ..a.clone() }, "a clock that counts otherwise"),
            (MediaInfo { video: vec![VideoStream { rate: FrameRate::new(50, 1), ..a.video[0].clone() }], ..a.clone() }, "another rate"),
        ] {
            assert!(!same_time(&a, &b) && !same_time(&b, &a), "{why}");
        }
        let zero = one(Some(0), 50, "");
        assert!(!same_time(&zero, &zero.clone()), "a clock that begins at 0 says nothing");
    }
    #[test]
    fn another_recording_brings_its_own_facts() {
        let mut a = MediaInfo { duration: Time::SECOND * 5, color_space: "nlog".into(), ..Default::default() };
        a.video.push(VideoStream { width: 3840, height: 2160, rate: FrameRate::new(25, 1), ..Default::default() });
        let mut b = a.clone();
        assert!(differences(&a, &b).is_empty());
        b.duration = Time::SECOND * 4;
        b.video[0].width = 1920;
        b.color_space = "rec709".into();
        assert_eq!(differences(&a, &b).len(), 3);
    }
}
