//! Lighter copies of media: proxies (smaller, of the camera or rendered here) and optimised media (full size in an editing codec, in the cache).
//! Both hold the same frames as the original, frame by frame, and its code values; whoever shows them says so, renders take the original.
//!
//! A proxy belongs to the project (`MediaItem::proxy_path`). Optimised media belongs to the original's content (its fingerprint): it is found again
//! under any name, by any project, and means nothing any more when the file becomes another one.
use crate::analysis;
use crate::export::{ExportSettings, Exporter};
use parking_lot::Mutex;
use pn_base::*;
use pn_media::{AudioCodec, VideoCodec};
use pn_model::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Where rendered proxies of a project are: its own folder, where it may be written into (`chosen`).
pub fn folder(p: &Project) -> PathBuf {
    crate::chosen::folder(p, &p.folders.proxies).unwrap_or_else(|| cache_dir().join("proxies"))
}
/// Where optimised media is.
pub fn optimised_folder() -> PathBuf {
    cache_dir().join("optimised")
}
// ------------------------------------------------------------------ the same frames
/// Why a file cannot stand in for the pictures of another one.
pub fn differs(of: &MediaInfo, by: &MediaInfo) -> Option<String> {
    let (Some(a), Some(b)) = (of.video.first(), by.video.first()) else { return Some("it has no picture".into()) };
    if (a.rate.num as i64 * b.rate.den as i64) != (b.rate.num as i64 * a.rate.den as i64) {
        return Some(format!("it has {:.3} frames per second instead of {:.3}", b.rate.fps(), a.rate.fps()));
    }
    // containers round the end differently; a frame more or less is never asked for
    if (a.frames - b.frames).abs() > 1 || (a.frames == 0 && (of.duration - by.duration).abs().0 > FLICKS / 4) {
        return Some(format!("it has {} frames instead of {}", b.frames, a.frames));
    }
    let shape = |v: &VideoStream| v.width as f64 / v.height.max(1) as f64;
    if (shape(a) / shape(b) - 1.0).abs() > 0.02 {
        return Some(format!("its picture has another shape ({} × {} instead of {} × {})", b.width, b.height, a.width, a.height));
    }
    None
}
/// An item as its file is turned: what stands in for the file is made and compared without the turns of a person, which are done when it is shown.
fn filed(m: &MediaItem) -> std::borrow::Cow<'_, MediaItem> {
    if m.decode.turn == 0 {
        return std::borrow::Cow::Borrowed(m);
    }
    let mut n = m.clone();
    n.set_turn(0);
    std::borrow::Cow::Owned(n)
}
/// The low-resolution copy that a camera (or another program) put beside a file, if it holds the same frames.
pub fn of_camera(path: &Path, info: &MediaInfo) -> Option<PathBuf> {
    beside(path).into_iter().find(|p| p.is_file() && pn_gpu::autorelease(|| pn_media::probe(p)).is_ok_and(|i| differs(info, &i).is_none()))
}
/// Names a copy may have.
pub(crate) fn beside(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().map(|s| s.to_string_lossy().into_owned())) else { return vec![] };
    let mut v = vec![];
    // DJI, GoPro (older)
    v.extend(["LRF", "lrf", "LRV", "lrv"].map(|e| path.with_extension(e)));
    // GoPro: GX010034.MP4 and GL010034.LRV
    if let Some(rest) = stem.strip_prefix("GX").or(stem.strip_prefix("GH")) {
        v.push(dir.join(format!("GL{rest}.LRV")));
    }
    // Sony: CLIP/C0001.MP4 and SUB/C0001S03.MP4, or side by side when they were copied into one folder
    if let Some(card) = dir.parent() {
        v.push(card.join("SUB").join(format!("{stem}S03.MP4")));
    }
    v.push(dir.join(format!("{stem}S03.MP4")));
    let named = |n: &str| dir.file_name().is_some_and(|d| d.eq_ignore_ascii_case(n));
    if let Some(card) = dir.parent() {
        // XDCAM discs and XAVC of broadcast cameras: Clip/C0001.MXF and Sub/C0001S01.MXF or Sub/C0001S03.MP4
        if named("Clip") {
            v.extend(["S01.MXF", "S03.MP4"].map(|e| card.join("Sub").join(format!("{stem}{e}"))));
        }
        // Panasonic P2: CONTENTS/VIDEO/0001AB.MXF and CONTENTS/PROXY/0001AB.MP4
        if named("VIDEO") {
            v.push(card.join("PROXY").join(format!("{stem}.MP4")));
        }
    }
    // Canon, beside the file in every container
    v.extend(["MP4", "MXF"].map(|e| dir.join(format!("{stem}_Proxy.{e}"))));
    // editors, proxy generators, cameras that keep a folder of them
    for d in ["Proxy", "Proxies", "proxy", "proxies", "PROXY"] {
        v.extend(["mov", "mp4", "MOV", "MP4"].map(|e| dir.join(d).join(format!("{stem}.{e}"))));
        v.push(dir.join(d).join(format!("{stem}_Proxy.mov")));
    }
    v
}
// ------------------------------------------------------------------ which media is hard to play
/// Why media needs a lighter copy on this Mac.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Hard {
    /// No hardware decodes it.
    Software,
    /// More pixels per second than one decoder keeps up with in two layers.
    Large,
    /// Frames depend on frames far away: every jump decodes many.
    LongGop,
}
/// `hardware`: whether its decoder is (None: it was not opened yet).
pub fn hard(v: &VideoStream, hardware: Option<bool>) -> Option<Hard> {
    let pixels = v.width as f64 * v.height as f64 * v.rate.fps();
    let uhd60 = 3840.0 * 2160.0 * 60.0;
    if v.codec == "image" {
        return None;
    }
    if hardware == Some(false) && pixels > 1920.0 * 1080.0 * 31.0 {
        return Some(Hard::Software);
    }
    if pixels > uhd60 * 1.05 {
        return Some(Hard::Large);
    }
    // long groups of a kind that costs a decoder most: 4:2:2 and AV1 of more than HD
    let heavy = v.chroma == 422 || v.codec == "av1" || v.codec == "vp9";
    (!v.intra_only && heavy && matches!(v.codec.as_str(), "h264" | "hevc" | "av1" | "vp9") && pixels > 1920.0 * 1080.0 * 61.0)
        .then_some(Hard::LongGop)
}
// ------------------------------------------------------------------ state
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    None,
    Ready {
        path: String,
    },
    /// The project names a file that is not there.
    Missing {
        path: String,
    },
    /// The file holds other frames than the original.
    Wrong {
        path: String,
        why: String,
    },
}
type Looked = HashMap<PathBuf, (pn_media::Stamp, std::result::Result<MediaInfo, String>)>;
/// What a file holds; looked at again when it has changed.
fn probed(p: &Path) -> std::result::Result<MediaInfo, String> {
    static M: OnceLock<Mutex<Looked>> = OnceLock::new();
    let at = pn_media::stamp(p).map_err(|e| format!("{e:#}"))?;
    let c = M.get_or_init(Default::default);
    if let Some((_, r)) = c.lock().get(p).filter(|x| x.0 == at) {
        return r.clone();
    }
    let r = pn_gpu::autorelease(|| pn_media::probe(p)).map_err(|e| format!("{e:#}"));
    let mut g = c.lock();
    if g.len() > 4096 {
        g.clear()
    }
    g.insert(p.into(), (at, r.clone()));
    r
}
/// The proxy of a media item, looked at.
pub fn state(m: &MediaItem) -> State {
    let path = m.proxy_path.clone();
    if path.is_empty() {
        return State::None;
    }
    if !Path::new(&path).is_file() {
        return State::Missing { path };
    }
    if m.proxy_of_another() {
        return State::Wrong { path, why: "it was made of another recording than the one that is there now".into() };
    }
    match probed(Path::new(&path)) {
        Err(why) => State::Wrong { path, why },
        Ok(i) => match differs(&filed(m).info, &i) {
            Some(why) => State::Wrong { path, why },
            None => State::Ready { path },
        },
    }
}
/// A file that may be the proxy of a media item.
pub fn check(m: &MediaItem, path: &Path) -> Result<()> {
    let i = probed(path).map_err(|e| anyhow!("{}: {e}", path.display()))?;
    if let Some(why) = differs(&filed(m).info, &i) {
        bail!("{} is no proxy of '{}': {why}", path.display(), m.name)
    }
    Ok(())
}
/// Proxies in a folder, by name: of media that has none, or one that is not there any more.
pub fn find(p: &Project, ids: &[Id], folder: &Path) -> Vec<(Id, PathBuf)> {
    let mut files: HashMap<String, Vec<PathBuf>> = HashMap::new();
    fn walk(d: &Path, depth: u32, out: &mut HashMap<String, Vec<PathBuf>>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() && depth > 0 => walk(&p, depth - 1, out),
                Ok(t) if t.is_file() => {
                    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                    out.entry(stem).or_default().push(p)
                }
                _ => {}
            }
        }
    }
    walk(folder, 4, &mut files);
    let mut out = vec![];
    for m in p.media.values().filter(|m| (ids.is_empty() || ids.contains(&m.id)) && m.info.has_video() && !m.info.is_still()) {
        if ids.is_empty() && matches!(state(m), State::Ready { .. }) {
            continue;
        }
        let stem = file_stem(&m.path).to_lowercase();
        let names = [
            stem.clone(),
            format!("{stem}s03"),
            format!("{stem}_proxy"),
            format!("{stem}-proxy"),
            format!("{:016x}", m.info.fingerprint ^ m.id),
        ];
        let mut c: Vec<&PathBuf> = names.iter().filter_map(|n| files.get(n)).flatten().collect();
        c.extend(files.iter().filter(|(k, _)| k.starts_with(&format!("{:016x}-", m.info.fingerprint ^ m.id))).flat_map(|x| x.1));
        if let Some(f) = c.into_iter().find(|f| **f != Path::new(&m.path) && check(m, f).is_ok()) {
            out.push((m.id, f.clone()))
        }
    }
    out
}
// ------------------------------------------------------------------ making them
/// The same pictures, code values and tags as the original.
fn settings(v: &VideoStream, codec: VideoCodec, height: u32) -> ExportSettings {
    ExportSettings {
        codec,
        height,
        audio: AudioCodec::None,
        raw: true,
        full_range: v.tags.full_range,
        tags: Some([v.tags.primaries, v.tags.transfer, v.tags.matrix]),
        timecode_track: false,
        quality: 0.6,
        ..Default::default()
    }
}
fn stream(m: &MediaItem) -> Result<&VideoStream> {
    m.info.video.first().filter(|_| !m.info.is_still()).with_context(|| format!("'{}' has no moving picture", m.name))
}
pub fn proxy_file(p: &Project, m: &MediaItem, height: u32) -> PathBuf {
    folder(p).join(format!("{:016x}-{height}.mov", m.info.fingerprint ^ m.id))
}
/// The file that `generate` makes.
pub fn target(p: &Project, m: &MediaItem, height: u32) -> Result<PathBuf> {
    Ok(proxy_file(p, m, lower(stream(&filed(m))?, height)))
}
fn lower(v: &VideoStream, height: u32) -> u32 {
    height.clamp(180, 2160).min(v.height) & !1
}
/// What a file that stands in for an item is rendered from.
fn film(p: &Project, m: &MediaItem) -> (ProjectRef, SequenceRef) {
    analysis::media_timeline(p, &filed(m), 0)
}
/// Renders a proxy when nothing else is to be done. `overwrite`: what is at its place may go; in Pounce's own folder it always may, in one that
/// the project names it is a file like others.
pub fn generate(ex: &Arc<Exporter>, p: &Project, m: &MediaItem, codec: VideoCodec, height: u32, overwrite: bool) -> Result<(Id, PathBuf)> {
    let m = &*filed(m);
    let v = stream(m)?;
    let h = lower(v, height);
    let path = proxy_file(p, m, h);
    let replace = overwrite || path.parent().is_some_and(|d| pn_model::guard::reserved(d).is_some());
    ensure!(replace || std::fs::symlink_metadata(&path).is_err(), "{} exists; pass overwrite=true to replace it, or attach it (media_proxy op=status)", path.display());
    let (proj, seq) = film(p, m);
    Ok((ex.add_background(proj, seq, &path, settings(v, codec, h), replace)?, path))
}
pub fn optimised_file(m: &MediaItem) -> PathBuf {
    optimised_folder().join(optimised_name(m))
}
fn optimised_name(m: &MediaItem) -> String {
    format!("{:016x}-{}.mov", m.info.fingerprint, m.info.file_size)
}
/// The file is still the one that was imported: its size and its ends, whatever its date says. One that is not there cannot have changed.
fn unchanged(m: &MediaItem) -> bool {
    let p = Path::new(&m.path);
    // of a recording in pieces the size is that of all of them
    let size = |n: u64| n == m.info.file_size || !pn_media::others(p).is_empty();
    let (Ok(f), Ok(ends)) = (std::fs::metadata(p), pn_media::fingerprint(p)) else { return true };
    m.info.container == "image_sequence" || size(f.len()) && ends == m.info.fingerprint
}
/// Renders optimised media: the whole picture in ProRes, which any frame of can be had at once.
pub fn optimise(ex: &Arc<Exporter>, p: &Project, m: &MediaItem) -> Result<(Id, PathBuf)> {
    let m = &*filed(m);
    let v = stream(m)?;
    ensure!(m.info.fingerprint != 0, "'{}' cannot be told from other files", m.name);
    // (one that the document found replaced has the facts of the file that is there now)
    ensure!(m.replaced.is_none() && unchanged(m), "{} is another file now than when it was imported: import it again, or relink it, first", m.path);
    ensure!(!v.alpha, "'{}' has transparency, which optimised media does not keep", m.name);
    let codec = if v.alpha || v.chroma == 444 { VideoCodec::Prores4444 } else { VideoCodec::Prores422Hq };
    let path = optimised_file(m);
    let (proj, seq) = film(p, m);
    Ok((ex.add_background(proj, seq, &path, settings(v, codec, v.height & !1), true)?, path))
}
/// Optimised media that is there, for the plans of playback (`pn_render::optimised`); what was made of a file that has changed since is none.
/// Whether something came or went.
pub fn look(p: &Project) -> bool {
    // (whenever something begins to play: the folder is read once, not asked for each of thousands of recordings)
    let dir = optimised_folder();
    let there: std::collections::HashSet<std::ffi::OsString> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.file_name()).collect();
    let map: HashMap<u64, String> = p
        .media
        .values()
        .filter(|m| !there.is_empty() && m.info.fingerprint != 0 && m.info.video.first().is_some_and(|v| !v.alpha))
        .map(|m| (m, optimised_name(m)))
        .filter(|(_, n)| there.contains(std::ffi::OsStr::new(n)))
        .map(|(m, n)| (m, dir.join(n)))
        .filter(|(m, f)| f.is_file() && probed(f).is_ok_and(|i| differs(&filed(m).info, &i).is_none()) && unchanged(m))
        .map(|(m, f)| (m.info.fingerprint, f.to_string_lossy().into_owned()))
        .collect();
    pn_render::optimised::set(map)
}
/// Removes optimised media of these items (of none: all of it).
pub fn clear_optimised(items: &[&MediaItem]) -> (u64, u64) {
    let mut s = (0, 0);
    let files: Vec<PathBuf> = match items {
        // (what else lies there is nobody's here to remove)
        [] => std::fs::read_dir(optimised_folder())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| pn_base::cache::made("optimised", &e.file_name().to_string_lossy()) && e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .collect(),
        v => v.iter().map(|m| optimised_file(m)).collect(),
    };
    for f in files {
        let n = std::fs::metadata(&f).map_or(0, |m| m.len());
        if std::fs::remove_file(&f).is_ok() {
            s = (s.0 + 1, s.1 + n)
        }
    }
    s
}

// ------------------------------------------------------------------ by itself
/// Proxies that were rendered here, for media that has none.
pub fn made(p: &Project, ex: &Exporter) -> Vec<(Id, String)> {
    let there: Vec<PathBuf> = std::fs::read_dir(folder(p))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|e| e == "mov"))
        .collect();
    let live: Vec<String> = ex.list().into_iter().filter(|j| j.live()).map(|j| j.path).collect();
    let mut found = vec![];
    for m in p.media.values().filter(|m| m.proxy().is_empty() && m.info.has_video() && !m.info.is_still()) {
        let pre = format!("{:016x}-", m.info.fingerprint ^ m.id);
        let mine = there.iter().find(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&pre)));
        let Some(f) = mine.filter(|f| check(m, f).is_ok()) else { continue };
        let text = f.to_string_lossy().into_owned();
        if !live.contains(&text) {
            found.push((m.id, text))
        }
    }
    found
}
fn attach_made(doc: &Document, ex: &Exporter) -> Result<()> {
    let (opened, p) = doc.here();
    attach(doc, opened, &made(&p, ex))
}
/// Proxies that were made, each to its item, in the opening of the project that they were found in.
fn attach(doc: &Document, opened: u64, found: &[(Id, String)]) -> Result<()> {
    if !found.is_empty() {
        doc.edit_in(Some(opened), None, "Attach proxies", "", |p| {
            for (id, f) in found {
                if let Ok(m) = p.media_mut(*id) {
                    m.proxy_path = f.clone()
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
/// Optimised media is found when a project is opened and when some was made; with the setting on, what is hard to play gets proxies by itself.
pub(crate) fn connect(e: &Arc<crate::Engine>) {
    let (w, seen, busy) = (Arc::downgrade(e), AtomicU64::new(0), Arc::new(AtomicBool::new(false)));
    let busy2 = busy.clone();
    e.doc.listen(move |p, _| {
        let Some(e) = w.upgrade() else { return };
        // (nothing is made for a copy that is only looked at)
        if e.doc.is_copy() {
            return;
        }
        // decoding is chosen by project
        e.playback.set_decode(e.cache.settings().decode.get(&p.uuid).copied().unwrap_or(1).max(1));
        let now = e.doc.opened() << 32 ^ p.media.len() as u64;
        if seen.swap(now, AcqRel) == now || p.media.is_empty() || busy2.swap(true, AcqRel) {
            return;
        }
        let (w, busy) = (Arc::downgrade(&e), busy2.clone());
        sys::spawn("pounce.proxies", sys::Qos::Utility, move || {
            // an import adds one item after the other
            std::thread::sleep(Duration::from_millis(1500));
            busy.store(false, Release);
            if let Some(e) = w.upgrade() {
                let p = e.project();
                look(&p);
                if e.cache.settings().auto_proxies {
                    automatic(&e, &p)
                }
            }
        });
    });
    // a file may have been written over while Pounce was open
    let (w, busy) = (Arc::downgrade(e), Arc::new(AtomicBool::new(false)));
    e.playback.on_start(move || {
        if busy.swap(true, AcqRel) {
            return;
        }
        let (w, busy) = (w.clone(), busy.clone());
        sys::spawn("pounce.optimised", sys::Qos::Utility, move || {
            if let Some(e) = w.upgrade() {
                if look(&e.project()) {
                    e.playback.invalidate()
                }
            }
            busy.store(false, Release);
        });
    });
    let (w, done) = (Arc::downgrade(e), AtomicU64::new(0));
    e.exporter.on_change(move || {
        let Some(e) = w.upgrade() else { return };
        let n = e.exporter.list().iter().filter(|j| j.background && j.state == JobState::Done).count() as u64;
        if done.swap(n, AcqRel) == n {
            return;
        }
        let w = Arc::downgrade(&e);
        sys::spawn("pounce.proxies", sys::Qos::Utility, move || {
            if let Some(e) = w.upgrade() {
                look(&e.project());
                e.playback.invalidate();
                if e.cache.settings().auto_proxies
                    && let Err(x) = attach_made(&e.doc, &e.exporter)
                {
                    logw!("proxies", "{x:#}")
                }
                if let Err(x) = attach_asked(&e.doc, &e.exporter) {
                    logw!("proxies", "{x:#}")
                }
            }
        });
    });
}
/// Proxies that were asked for an item by something that does not wait for them (a watched folder): attached to it when they are made, while it is what
/// they were made of. (exporter, job, item, file: numbers of jobs and items are of one engine, and other engines of the process may have a copy of the
/// project, with the same ids)
static ASKED: Mutex<Vec<(std::sync::Weak<Exporter>, Id, Id, PathBuf)>> = Mutex::new(vec![]);
pub(crate) fn attach_when_made(ex: &Arc<Exporter>, job: Id, media: Id, path: PathBuf) {
    ASKED.lock().push((Arc::downgrade(ex), job, media, path))
}
fn attach_asked(doc: &Document, ex: &Exporter) -> Result<()> {
    let ready: Vec<(Id, PathBuf)> = {
        let mut l = ASKED.lock();
        let mut out = vec![];
        l.retain(|(of, job, m, f)| match ex.status(*job) {
            // (another engine's; of one that is gone, nobody's)
            _ if of.strong_count() == 0 => false,
            _ if !std::ptr::eq(of.as_ptr(), ex) => true,
            Some(s) if s.live() => true,
            Some(s) if s.state == JobState::Done => {
                out.push((*m, f.clone()));
                false
            }
            _ => false,
        });
        out
    };
    if ready.is_empty() {
        return Ok(());
    }
    let (opened, p) = doc.here();
    // (of an item that grew, the proxy of the whole: one of a part is no proxy of it any more)
    let fit: Vec<(Id, String)> = ready.into_iter().filter(|(m, f)| p.media.get(m).is_some_and(|x| check(x, f).is_ok())).map(|(m, f)| (m, f.to_string_lossy().into_owned())).collect();
    attach(doc, opened, &fit)
}
fn automatic(e: &Arc<crate::Engine>, p: &Project) {
    let queued: Vec<String> = e.exporter.list().into_iter().map(|j| j.path).collect();
    for m in p.media.values().filter(|m| (m.proxy_path.is_empty() || m.proxy_of_another()) && !m.offline) {
        let m = &*filed(m);
        let Ok(v) = stream(m) else { continue };
        let why = hard(v, None).or_else(|| hard(v, e.frames.source(&m.path, 0).ok().map(|s| s.is_hardware())));
        let Some(why) = why else { continue };
        let f = proxy_file(p, m, 1080u32.min(v.height) & !1);
        if f.is_file() || queued.contains(&f.to_string_lossy().into_owned()) {
            continue;
        }
        match generate(&e.exporter, p, m, VideoCodec::Prores422Proxy, 1080, false) {
            Ok(_) => logi!("proxies", "'{}' gets a proxy: {why:?}", m.name),
            Err(x) => logw!("proxies", "'{}': {x:#}", m.name),
        }
    }
    e.background.poke();
}
#[cfg(test)]
mod tests {
    use super::*;
    fn info(w: u32, h: u32, fps: i32, frames: i64) -> MediaInfo {
        let rate = FrameRate::new(fps, 1);
        let v = VideoStream {
            width: w,
            height: h,
            rate,
            frames,
            duration: rate.from_frame(frames),
            codec: "hevc".into(),
            chroma: 420,
            bit_depth: 10,
            ..Default::default()
        };
        MediaInfo { duration: v.duration, video: vec![v], ..Default::default() }
    }
    #[test]
    fn a_proxy_has_the_same_frames() {
        let a = info(3840, 2160, 60, 600);
        assert_eq!(differs(&a, &info(1280, 720, 60, 600)), None);
        assert_eq!(differs(&a, &info(1280, 720, 60, 599)), None);
        assert!(differs(&a, &info(1280, 720, 30, 300)).unwrap().contains("frames per second"));
        assert!(differs(&a, &info(1280, 720, 60, 500)).unwrap().contains("500 frames instead of 600"));
        assert!(differs(&a, &info(1280, 960, 60, 600)).unwrap().contains("another shape"));
        assert!(differs(&a, &MediaInfo::default()).is_some());
    }
    /// What is made for an item that a person turned is the picture as the file has it: it is turned when it is shown.
    #[test]
    fn a_turned_item_has_the_files_of_its_file() {
        let p = Project::default();
        let v = VideoStream { width: 1080, height: 1920, rotation: 90, par: 1.0, rate: FrameRate::new(25, 1), frames: 100, ..Default::default() };
        let mut m = MediaItem { info: MediaInfo { video: vec![v], ..Default::default() }, ..Default::default() };
        let of = |m: &MediaItem| {
            let (q, s) = film(&p, m);
            let v = q.media.values().next().unwrap().info.video[0].clone();
            ((s.width, s.height), (v.width, v.height, v.rotation), target(&p, m, 1080).unwrap())
        };
        let was = of(&m);
        assert_eq!((was.0, was.1), ((1080, 1920), (1080, 1920, 90)), "as the file says");
        for turn in [90, 180, 270] {
            m.set_turn(turn);
            assert_eq!(of(&m), was, "{turn}");
        }
        // and what there is is compared with the file
        let up = MediaInfo { video: vec![VideoStream { width: 540, height: 960, rate: FrameRate::new(25, 1), frames: 100, ..Default::default() }], ..Default::default() };
        assert!(differs(&m.info, &up).is_some() && differs(&filed(&m).info, &up).is_none());
    }
    #[test]
    fn what_is_hard_to_play() {
        let v = |f: &dyn Fn(&mut VideoStream)| {
            let mut v = info(3840, 2160, 60, 600).video.remove(0);
            f(&mut v);
            v
        };
        assert_eq!(hard(&v(&|_| {}), Some(true)), None);
        assert_eq!(hard(&v(&|v| v.chroma = 422), Some(true)), Some(Hard::LongGop));
        assert_eq!(hard(&v(&|v| (v.chroma, v.intra_only) = (422, true)), Some(true)), None);
        assert_eq!(hard(&v(&|v| v.codec = "av1".into()), None), Some(Hard::LongGop));
        assert_eq!(hard(&v(&|_| {}), Some(false)), Some(Hard::Software));
        assert_eq!(hard(&v(&|v| (v.width, v.height) = (7680, 4320)), Some(true)), Some(Hard::Large));
        assert_eq!(hard(&v(&|v| (v.codec, v.chroma) = ("prores_422_hq".into(), 422)), Some(true)), None);
        assert_eq!(hard(&v(&|v| (v.width, v.height, v.chroma) = (1920, 1080, 422)), Some(true)), None);
    }
    #[test]
    fn where_cameras_put_them() {
        let names = |p: &str| beside(Path::new(p)).iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert!(names("/card/DCIM/DJI_0001.MP4").contains(&"/card/DCIM/DJI_0001.LRF".to_string()));
        assert!(names("/card/M4ROOT/CLIP/C0001.MP4").contains(&"/card/M4ROOT/SUB/C0001S03.MP4".to_string()));
        assert!(names("/x/GX010034.MP4").contains(&"/x/GL010034.LRV".to_string()));
        assert!(names("/x/A001.mov").contains(&"/x/Proxy/A001.mov".to_string()));
        for (file, copy) in [
            // GoPro, before HERO 8
            ("/x/GOPR0034.MP4", "/x/GOPR0034.LRV"),
            ("/x/GH010034.MP4", "/x/GL010034.LRV"),
            ("/x/C0001.MP4", "/x/C0001S03.MP4"),
            ("/d/XDROOT/Clip/C0001.MXF", "/d/XDROOT/Sub/C0001S01.MXF"),
            ("/d/XDROOT/Clip/C0001.MXF", "/d/XDROOT/Sub/C0001S03.MP4"),
            ("/c/A001C001_260101AB_CANON.MP4", "/c/A001C001_260101AB_CANON_Proxy.MP4"),
            ("/c/CONTENTS/CLIPS001/A001C001_260101AB_CANON.MXF", "/c/CONTENTS/CLIPS001/A001C001_260101AB_CANON_Proxy.MXF"),
            ("/p/CONTENTS/VIDEO/0001AB.MXF", "/p/CONTENTS/PROXY/0001AB.MP4"),
            ("/f/DSCF0001.MOV", "/f/PROXY/DSCF0001.MOV"),
        ] {
            assert!(names(file).contains(&copy.to_string()), "{file}: {:?}", names(file));
        }
        // (a folder of no disc has no such neighbours)
        assert!(!names("/x/y/C0001.MXF").iter().any(|n| n.contains("S01.MXF") || n.contains("PROXY/C0001.MP4") && n.contains("/x/PROXY")));
    }
    /// Two engines in one process with copies of one project: a proxy that a watched folder of the one asked for is not taken (nor dropped) by the other,
    /// whose job of that number is another one or none.
    #[test]
    fn a_proxy_asked_for_is_of_the_engine_that_asked() {
        let _home = Home::new();
        let (one, other) = (crate::Engine::new(), crate::Engine::new());
        let f = PathBuf::from(format!("/no/such/asked-{}-{:p}.mov", std::process::id(), Arc::as_ptr(&one.exporter)));
        let there = || ASKED.lock().iter().any(|x| x.3 == f);
        attach_when_made(&one.exporter, 6, 1, f.clone());
        attach_asked(&other.doc, &other.exporter).unwrap();
        assert!(there(), "the other engine dropped it");
        // (its own engine has no job 6: it goes)
        attach_asked(&one.doc, &one.exporter).unwrap();
        assert!(!there());
    }
}
