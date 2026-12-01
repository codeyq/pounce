//! Recordings that cameras write as several files: chapters (GoPro), pieces of 4 GB (DJI, AVCHD), and the sound of P2 cards, which lies beside the
//! picture. They are read as one file: their bytes one after the other, their tables joined. Only names decide nothing: a piece must begin where
//! the one before ends.
use crate::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// More pieces no recording has.
const MOST: usize = 500;
/// DJI begins a new file a little before 4 GB.
const DJI_PIECE: u64 = 3_300_000_000;
/// AVCHD cards hold files of at most 2 or 4 GB.
const AVCHD_PIECE: u64 = 1_900_000_000;

/// What a recording consists of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spans {
    /// The files that follow each other, this one first.
    pub pieces: Vec<PathBuf>,
    /// Files with further sound of the same recording.
    pub sound: Vec<PathBuf>,
}
impl Spans {
    pub fn files(&self) -> Vec<PathBuf> {
        self.pieces.iter().chain(&self.sound).cloned().collect()
    }
    pub fn several(&self) -> bool {
        self.pieces.len() + self.sound.len() > 1
    }
}
/// Tests: the size from which files of AVCHD are pieces; 0 = the real one.
#[doc(hidden)]
pub fn cut_at(bytes: u64) {
    CUT.store(bytes, std::sync::atomic::Ordering::Relaxed)
}
static CUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn avchd_piece() -> u64 {
    match CUT.load(std::sync::atomic::Ordering::Relaxed) {
        0 => AVCHD_PIECE,
        n => n,
    }
}
type Key = (PathBuf, u64, Option<std::time::SystemTime>);
static KNOWN: Mutex<Option<HashMap<Key, Spans>>> = Mutex::new(None);

/// The files of the recording that begins with `path`.
pub fn spans(path: &Path) -> Spans {
    let alone = || Spans { pieces: vec![path.to_path_buf()], sound: vec![] };
    let Some((name, dir)) = path.file_name().and_then(|n| n.to_str()).zip(path.parent()) else { return alone() };
    let Some(kind) = Kind::of(name, dir) else { return alone() };
    let Ok(m) = std::fs::metadata(path) else { return alone() };
    if !kind.worth(m.len()) {
        return alone();
    }
    // pieces that appear later (a card that is still being copied) change the date of the folder, not of the file
    let near = std::fs::metadata(dir).ok().and_then(|d| d.modified().ok());
    let key = (path.to_path_buf(), m.len(), near);
    if let Some(s) = KNOWN.lock().ok().and_then(|k| k.as_ref()?.get(&key).cloned()) {
        return s;
    }
    let s = kind.find(path, dir);
    if let Ok(mut k) = KNOWN.lock() {
        let k = k.get_or_insert_with(HashMap::new);
        if k.len() > 4096 {
            k.clear()
        }
        k.insert(key, s.clone());
    }
    s
}
/// Is a file a piece of a recording that begins with another one? Then that one.
pub fn begins_with(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let mut at = path.to_path_buf();
    let mut found = None;
    for _ in 0..MOST {
        let Some(b) = before(at.file_name()?.to_str()?, dir).map(|n| dir.join(n)).filter(|p| p.is_file()) else { break };
        if spans(&b).pieces.iter().any(|p| p == path) {
            found = Some(b.clone());
        } else if found.is_some() {
            break;
        }
        at = b;
    }
    found
}
enum Kind {
    /// Camera prefix, chapter, number, extension.
    GoPro(String, u32, String, String),
    /// What stands before the number (with the time), the number, what stands behind it.
    Dji(Option<i64>, u32, String),
    Avchd(u32, String),
    P2(String),
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
/// Seconds of "20260903064512".
fn stamp(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(4, 6)?, n(6, 8)?);
    if s.len() != 14 || !digits(s) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // days from civil (Howard Hinnant)
    let y = if m <= 2 { y - 1 } else { y };
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = y.div_euclid(400) * 146_097 + y.rem_euclid(400) * 365 + y.rem_euclid(400) / 4 - y.rem_euclid(400) / 100 + doy;
    Some(days * 86_400 + n(8, 10)? * 3600 + n(10, 12)? * 60 + n(12, 14)?)
}
/// (time, number, rest) of "DJI_20260903064512_0001_D.MP4" or "DJI_0001.MP4".
fn dji(name: &str) -> Option<(Option<i64>, u32, String)> {
    let r = name.strip_prefix("DJI_")?;
    let up = name.to_ascii_uppercase();
    if !up.ends_with(".MP4") && !up.ends_with(".MOV") {
        return None;
    }
    let (first, rest) = r.split_at(r.find(['_', '.'])?);
    if let Some(t) = stamp(first) {
        let r = &rest[1..];
        let (n, rest) = r.split_at(r.find(['_', '.'])?);
        return (digits(n) && n.len() <= 6).then(|| Some((Some(t), n.parse().ok()?, rest.to_string())))?;
    }
    (digits(first) && first.len() <= 6).then(|| Some((None, first.parse().ok()?, rest.to_string())))?
}
/// Name of the file before one, as cameras count.
fn before(name: &str, dir: &Path) -> Option<String> {
    match Kind::of(name, dir)? {
        Kind::GoPro(p, c, n, e) if c > 1 => Some(format!("{p}{:02}{n}.{e}", c - 1)),
        Kind::Avchd(n, e) if n > 0 => Some(format!("{:05}.{e}", n - 1)),
        Kind::Dji(t, n, rest) if n > 0 => find_dji(dir, n - 1, &rest, t.is_some()).and_then(|p| Some(p.file_name()?.to_str()?.to_string())),
        _ => None,
    }
}
/// The file of DJI with a number, in a folder.
fn find_dji(dir: &Path, n: u32, rest: &str, timed: bool) -> Option<PathBuf> {
    if !timed {
        return [4usize, 3].iter().map(|w| dir.join(format!("DJI_{n:0w$}{rest}"))).find(|p| p.is_file());
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|x| x.to_str()).and_then(dji).is_some_and(|d| d.0.is_some() && d.1 == n && d.2 == rest))
        .collect();
    v.sort();
    // two of one number: nobody knows which
    (v.len() == 1).then(|| v.pop())?
}
impl Kind {
    fn of(name: &str, dir: &Path) -> Option<Kind> {
        let up = name.to_ascii_uppercase();
        if ["GX", "GH", "GL"].iter().any(|p| up.starts_with(p)) && name.is_ascii() && name.len() == 12 && digits(&name[2..8]) && matches!(&up[8..], ".MP4" | ".360") {
            return Some(Kind::GoPro(name[..2].into(), name[2..4].parse().ok()?, name[4..8].into(), name[9..].into()));
        }
        if let Some((t, n, rest)) = dji(name) {
            return Some(Kind::Dji(t, n, rest));
        }
        let parent = dir.file_name().and_then(|d| d.to_str()).unwrap_or("").to_ascii_uppercase();
        if parent == "STREAM" && name.is_ascii() && name.len() == 9 && digits(&name[..5]) && up.ends_with(".MTS") {
            return Some(Kind::Avchd(name[..5].parse().ok()?, name[6..].into()));
        }
        if parent == "VIDEO" && up.ends_with(".MXF") {
            return Some(Kind::P2(name[..name.len() - 4].into()));
        }
        None
    }
    /// Files that are too small are whole recordings.
    fn worth(&self, len: u64) -> bool {
        match self {
            Kind::GoPro(_, c, ..) => *c == 1,
            Kind::Dji(..) => len >= DJI_PIECE,
            Kind::Avchd(..) => len >= avchd_piece(),
            Kind::P2(_) => true,
        }
    }
    fn find(&self, path: &Path, dir: &Path) -> Spans {
        let mut s = Spans { pieces: vec![path.to_path_buf()], sound: vec![] };
        match self {
            Kind::GoPro(p, _, n, e) => {
                for c in 2..100 {
                    let f = dir.join(format!("{p}{c:02}{n}.{e}"));
                    if !f.is_file() || !alike(path, &f) {
                        break;
                    }
                    s.pieces.push(f);
                }
            }
            Kind::Dji(t, n, rest) => {
                let (mut at, mut n) = (*t, *n);
                while s.pieces.len() < MOST {
                    let last = &s.pieces[s.pieces.len() - 1];
                    if std::fs::metadata(last).map_or(0, |m| m.len()) < DJI_PIECE {
                        break;
                    }
                    let Some(f) = find_dji(dir, n + 1, rest, t.is_some()) else { break };
                    let Some(next) = f.file_name().and_then(|x| x.to_str()).and_then(dji) else { break };
                    if !alike(path, &f) || !follows(last, &f, at, next.0) {
                        break;
                    }
                    (at, n) = (next.0, next.1);
                    s.pieces.push(f);
                }
            }
            Kind::Avchd(n, e) => {
                for k in n + 1..n + MOST as u32 {
                    let last = &s.pieces[s.pieces.len() - 1];
                    if std::fs::metadata(last).map_or(0, |m| m.len()) < avchd_piece() {
                        break;
                    }
                    let f = dir.join(format!("{k:05}.{e}"));
                    match clocks(last).zip(clocks(&f)) {
                        // at most half a second of a 90 kHz clock between them, in either direction: pictures are stored out of order
                        Some((a, b)) if f.is_file() && (b.0 - a.1 + 45_000).rem_euclid(1 << 33) < 90_000 => s.pieces.push(f),
                        _ => break,
                    }
                }
            }
            Kind::P2(stem) => {
                let sound = dir.parent().map(|p| p.join("AUDIO"));
                let find = |k: u32| ["MXF", "mxf"].iter().find_map(|e| Some(sound.as_ref()?.join(format!("{stem}{k:02}.{e}"))).filter(|p| p.is_file()));
                for k in 0..16 {
                    let Some(f) = find(k) else { break };
                    s.sound.push(f);
                }
            }
        }
        s
    }
}
/// First and last presentation time of the pictures of a transport stream, on its 90 kHz clock.
fn clocks(path: &Path) -> Option<(i64, i64)> {
    const PART: usize = 4 << 20;
    let r = Reader::open(path).ok()?;
    let head = r.read_some(0, PART);
    let (size, at) = mpegts::sniff(&head)?;
    let times = |b: &[u8]| -> Vec<i64> {
        b.chunks_exact(size).filter_map(|p| picture_time(p.get(..188)?)).collect()
    };
    let first = times(head.get(at..)?).into_iter().next()?;
    let packets = r.len.saturating_sub(at as u64) / size as u64;
    let from = at as u64 + packets.saturating_sub((PART / size) as u64) * size as u64;
    let last = times(&r.read_some(from, PART)).into_iter().max_by_key(|t| (t - first).rem_euclid(1 << 33))?;
    Some((first, last))
}
/// Presentation time in a packet that begins a picture.
fn picture_time(p: &[u8]) -> Option<i64> {
    if p[0] != 0x47 || p[1] & 0x40 == 0 {
        return None;
    }
    let at = match p[3] >> 4 & 3 {
        1 => 4,
        3 => 5 + p[4] as usize,
        _ => return None,
    };
    let h = p.get(at..at + 14)?;
    if h[..3] != [0, 0, 1] || !(0xe0..=0xef).contains(&h[3]) || h[7] & 0x80 == 0 {
        return None;
    }
    let b = |i: usize| h[i] as i64;
    Some((b(9) >> 1 & 7) << 30 | b(10) << 22 | (b(11) >> 1) << 15 | b(12) << 7 | b(13) >> 1)
}
/// The same streams in the same way.
fn alike(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (open_alone(a), open_alone(b)) else { return false };
    joinable(&a, &b).is_ok()
}
/// The second file was begun when the first ended.
fn follows(a: &Path, b: &Path, ta: Option<i64>, tb: Option<i64>) -> bool {
    let Ok(x) = open_alone(a) else { return false };
    let begun = |c: &Container| c.meta.get("x.created").and_then(|s| s.parse::<i64>().ok());
    let gap = match (ta, tb) {
        (Some(a), Some(b)) => b - a,
        _ => match (begun(&x), open_alone(b).ok().as_ref().and_then(begun)) {
            (Some(a), Some(b)) => b - a,
            _ => return false,
        },
    };
    (gap as f64 - x.duration.secs()).abs() <= 4.0
}
/// Why files cannot be read as one.
fn joinable(a: &Container, b: &Container) -> Result<()> {
    let tracks = |c: &Container| c.tracks.iter().filter(|t| matches!(t.kind, crate::Kind::Video | crate::Kind::Audio)).cloned().collect::<Vec<_>>();
    let (x, y) = (tracks(a), tracks(b));
    ensure!(!x.is_empty() && x.len() == y.len(), "they have other streams");
    for (p, q) in x.iter().zip(&y) {
        ensure!(p.kind == q.kind && p.codec == q.codec && p.fourcc == q.fourcc && p.timescale == q.timescale && p.framing == q.framing, "their streams differ");
        ensure!(p.ts.is_none() && q.ts.is_none() && p.desc_runs.is_empty() && q.desc_runs.is_empty(), "streams of this kind are not joined");
        let config = |t: &Track| t.atoms.iter().filter(|a| matches!(a.0.as_str(), "avcC" | "hvcC" | "av1C")).cloned().collect::<Vec<_>>();
        ensure!(config(p) == config(q), "their streams are coded in other ways");
        if let (Some(v), Some(w)) = (&p.video, &q.video) {
            ensure!((v.coded_w, v.coded_h, v.rotation, v.bit_depth, v.chroma) == (w.coded_w, w.coded_h, w.rotation, w.bit_depth, w.chroma), "their pictures differ");
        }
        if let (Some(v), Some(w)) = (&p.audio, &q.audio) {
            ensure!((v.sample_rate, v.channels, v.bytes_per_frame) == (w.sample_rate, w.channels, w.bytes_per_frame), "their sound differs");
        }
    }
    Ok(())
}
fn names(v: &[PathBuf]) -> String {
    v.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ")
}
/// One container of several files.
pub fn join(s: &Spans) -> Result<Container> {
    let reader = Reader::joined(&s.files())?;
    let mut base = std::fs::metadata(&s.pieces[0]).map_or(0, |m| m.len());
    let mut c = open_alone(&s.pieces[0])?;
    // a transport stream that was cut is whole when its pieces are put together
    if c.tracks.iter().any(|t| t.ts.is_some()) {
        let layout = mpegts::sniff(&reader.read_some(0, 4096)).context("it is no transport stream")?;
        let mut c = mpegts::open(reader, layout)?;
        c.meta.insert("segments".into(), names(&s.pieces));
        vendor::finish(&mut c, &s.pieces[0]);
        return Ok(c);
    }
    for p in &s.pieces[1..] {
        let len = std::fs::metadata(p).map_or(0, |m| m.len());
        let next = open_alone(p).and_then(|n| joinable(&c, &n).map(|()| n)).with_context(|| format!("{} is no part of {}", p.display(), s.pieces[0].display()))?;
        append(&mut c, next, base)?;
        base += len;
    }
    for p in &s.sound {
        let len = std::fs::metadata(p).map_or(0, |m| m.len());
        let next = open_alone(p)?;
        let id = c.tracks.iter().map(|t| t.id).max().unwrap_or(0);
        for (k, mut t) in next.tracks.into_iter().filter(|t| t.kind == crate::Kind::Audio).enumerate() {
            let mut v = (*t.samples).clone();
            v.iter_mut().for_each(|x| x.offset += base);
            (t.samples, t.id) = (Arc::new(v), id + 1 + k as u32);
            c.duration = c.duration.max(t.duration);
            c.tracks.push(t);
        }
        base += len;
    }
    if s.pieces.len() > 1 {
        c.meta.insert("segments".into(), names(&s.pieces));
    }
    if !s.sound.is_empty() {
        c.meta.insert("sound_files".into(), names(&s.sound));
    }
    c.reader = reader;
    Ok(c)
}
/// The tables of a file that begins at byte `base` of the whole, behind those that are there. Pictures go on where the last one ended; sound
/// stays with its pictures.
fn append(c: &mut Container, next: Container, base: u64) -> Result<()> {
    let end = c.tracks.iter().find(|t| t.kind == crate::Kind::Video).or(c.tracks.first()).map_or(c.duration, |t| frame_end(t));
    let tracks: Vec<usize> = (0..c.tracks.len()).filter(|i| matches!(c.tracks[*i].kind, crate::Kind::Video | crate::Kind::Audio)).collect();
    let theirs: Vec<Track> = next.tracks.into_iter().filter(|t| matches!(t.kind, crate::Kind::Video | crate::Kind::Audio)).collect();
    for (i, t) in tracks.into_iter().zip(theirs) {
        let mine = &mut c.tracks[i];
        // on the clock of the track
        let shift = (end - mine.start + t.start).to_scale(mine.timescale);
        let mut v = std::mem::take(Arc::make_mut(&mut mine.samples));
        let decode = v.last().map_or(0, |x| x.dts + x.dur as i64);
        let first = t.samples.first().map_or(0, |x| x.dts);
        ensure!(v.len() + t.samples.len() <= 1 << 28, "too many samples");
        let pcm = t.audio.as_ref().is_some_and(|a| a.bytes_per_frame > 0 && a.frames_per_packet <= 1) && t.codec == "pcm";
        let limit = if t.duration > Time::ZERO { t.duration.to_scale(t.timescale) } else { i64::MAX };
        let packets = mine.kind == crate::Kind::Audio && !pcm;
        if let (true, Some(x), Some(a)) = (packets, v.last_mut(), &mine.audio) {
            // the last packet is as long as the others: what its file cut off is decoded all the same, and has to be known to overlap
            if a.frames_per_packet > 0 && mine.timescale == a.sample_rate as i64 {
                x.dur = x.dur.max(a.frames_per_packet)
            }
        }
        if packets {
            mine.joins.push((v.len(), shift));
        }
        for x in t.samples.iter() {
            // what a file only holds behind its end
            if packets && x.pts >= limit {
                continue;
            }
            v.push(Sample { offset: x.offset + base, pts: x.pts + shift, dts: (x.dts - first + decode).max(decode), ..*x });
        }
        mine.duration = end - mine.start + t.start + t.duration;
        mine.samples = Arc::new(v);
    }
    c.duration = c.tracks.iter().filter(|t| matches!(t.kind, crate::Kind::Video | crate::Kind::Audio)).map(|t| t.start + t.duration).max().unwrap_or(c.duration);
    Ok(())
}
/// Where the last picture ends, on the media clock.
fn frame_end(t: &Track) -> Time {
    let ix = frame_index(t);
    match ix.frames.last() {
        Some(f) => f.1 + f.2,
        None => t.start + t.duration,
    }
}
