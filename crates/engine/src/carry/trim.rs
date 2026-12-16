//! Parts of movies without changing a picture: the packets that are needed are copied, tables are written anew, pictures and sound stay bit for
//! bit what the camera wrote. The part begins at a picture that can be decoded by itself (long groups of pictures keep what comes before it),
//! timecode goes on from there. For QuickTime and MP4 files whose tables lie in one place, MXF, AVI and Matroska of pictures that are each whole by themselves
//! (`pn_mxf::cut`, `avi`, `mkv`), and runs of numbered pictures (each picture is a file: the part is the files of its pictures); every other file is copied as a whole.
mod avi;
mod mkv;
use pn_base::*;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// Tables larger than this are damage.
const MAX_MOOV: u64 = 1 << 30;
const MAX_SAMPLES: usize = 40_000_000;
/// Packets of compressed sound that a decoder wants before the first one that is heard.
const PREROLL: usize = 3;
/// Cutting has to be worth a file that is another one.
const WORTH: f64 = 0.9;

// ------------------------------------------------------------------ boxes
#[derive(Clone)]
struct Node {
    kind: [u8; 4],
    /// What stands before the children (version, counts), or everything.
    data: Vec<u8>,
    kids: Vec<Node>,
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?))
}
fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?))
}
const CONTAINERS: [&[u8; 4]; 6] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts"];
fn parse(mut b: &[u8], depth: usize) -> Option<Vec<Node>> {
    let mut v = vec![];
    while b.len() >= 8 {
        let size = u32_at(b, 0)? as usize;
        let kind: [u8; 4] = b[4..8].try_into().ok()?;
        let (head, size) = match size {
            0 => (8, b.len()),
            1 => (16, usize::try_from(u64_at(b, 8)?).ok()?),
            n => (8, n),
        };
        let body = b.get(head..size)?;
        if size < head {
            return None;
        }
        v.push(if CONTAINERS.contains(&&kind) && depth < 8 { Node { kind, data: vec![], kids: parse(body, depth + 1)? } } else { Node { kind, data: body.to_vec(), kids: vec![] } });
        b = &b[size..];
    }
    Some(v)
}
impl Node {
    fn leaf(kind: &[u8; 4], data: Vec<u8>) -> Node {
        Node { kind: *kind, data, kids: vec![] }
    }
    fn get(&self, kind: &[u8; 4]) -> Option<&Node> {
        self.kids.iter().find(|k| k.kind == *kind)
    }
    fn get_mut(&mut self, kind: &[u8; 4]) -> Option<&mut Node> {
        self.kids.iter_mut().find(|k| k.kind == *kind)
    }
    fn at(&self, path: &[&[u8; 4]]) -> Option<&Node> {
        path.iter().try_fold(self, |n, k| n.get(k))
    }
    fn set(&mut self, kind: &[u8; 4], data: Option<Vec<u8>>) {
        match (self.kids.iter().position(|k| k.kind == *kind), data) {
            (Some(i), Some(d)) => self.kids[i].data = d,
            (Some(i), None) => drop(self.kids.remove(i)),
            (None, Some(d)) => self.kids.push(Node::leaf(kind, d)),
            (None, None) => {}
        }
    }
    fn write(&self, out: &mut Vec<u8>) {
        let at = out.len();
        out.extend([0; 4]);
        out.extend(self.kind);
        out.extend(&self.data);
        self.kids.iter().for_each(|k| k.write(out));
        let n = (out.len() - at) as u32;
        out[at..at + 4].copy_from_slice(&n.to_be_bytes());
    }
}
// ------------------------------------------------------------------ reading
#[derive(Clone, Copy)]
struct Sample {
    dts: i64,
    pts: i64,
    dur: i64,
    at: u64,
    size: u32,
    sync: bool,
    chunk: u32,
    desc: u32,
}
struct Track {
    /// Index among the children of moov.
    index: usize,
    handler: [u8; 4],
    scale: i64,
    samples: Vec<Sample>,
    /// Media time that is shown at movie time `delay` (movie units).
    start: i64,
    delay: i64,
    /// A sound codec whose packets build on the ones before.
    packed_sound: bool,
    /// Frame rate of a timecode track: units per second, units per frame.
    tmcd: Option<(i64, i64)>,
}
impl Track {
    /// Of pictures, or of what was measured for each (depth, disparity): most cannot be decoded without the ones before.
    fn pictures(&self) -> bool {
        [b"vide", b"auxv"].contains(&&self.handler)
    }
}
struct Movie {
    file: File,
    ftyp: Vec<u8>,
    /// Boxes that are neither tables nor media (camera metadata), whole.
    other: Vec<Vec<u8>>,
    moov: Node,
    scale: i64,
    tracks: Vec<Track>,
}
fn table(n: &Node, width: usize) -> Option<(usize, &[u8])> {
    let c = u32_at(&n.data, 4)? as usize;
    let b = n.data.get(8..)?;
    (c <= MAX_SAMPLES && b.len() >= c.checked_mul(width)?).then_some((c, b))
}
fn samples(stbl: &Node) -> Option<Vec<Sample>> {
    let size = stbl.get(b"stsz")?;
    let (fixed, n) = (u32_at(&size.data, 4)?, u32_at(&size.data, 8)? as usize);
    if n > MAX_SAMPLES || fixed == 0 && size.data.len() < 12 + n * 4 {
        return None;
    }
    let mut v: Vec<Sample> = Vec::with_capacity(n);
    // chunks
    let offsets: Vec<u64> = match (stbl.get(b"stco"), stbl.get(b"co64")) {
        (Some(c), _) => table(c, 4).map(|(c, b)| (0..c).filter_map(|i| u32_at(b, i * 4).map(u64::from)).collect())?,
        (_, Some(c)) => table(c, 8).map(|(c, b)| (0..c).filter_map(|i| u64_at(b, i * 8)).collect())?,
        _ => return None,
    };
    let (runs, stsc) = table(stbl.get(b"stsc")?, 12)?;
    let run = |i: usize| Some((u32_at(stsc, i * 12)?, u32_at(stsc, i * 12 + 4)?, u32_at(stsc, i * 12 + 8)?));
    let mut r = 0;
    for (c, at) in offsets.iter().enumerate() {
        while r + 1 < runs && run(r + 1)?.0 as usize <= c + 1 {
            r += 1;
        }
        let (_, per, desc) = run(r)?;
        let mut at = *at;
        for _ in 0..per {
            if v.len() == n {
                break;
            }
            let s = if fixed != 0 { fixed } else { u32_at(&size.data, 12 + v.len() * 4)? };
            v.push(Sample { dts: 0, pts: 0, dur: 0, at, size: s, sync: true, chunk: c as u32, desc });
            at += s as u64;
        }
    }
    if v.len() != n {
        return None;
    }
    let (c, b) = table(stbl.get(b"stts")?, 8)?;
    let (mut i, mut t) = (0, 0i64);
    for k in 0..c {
        let (count, d) = (u32_at(b, k * 8)? as usize, u32_at(b, k * 8 + 4)? as i64);
        for s in v.iter_mut().skip(i).take(count) {
            (s.dts, s.pts, s.dur) = (t, t, d);
            t += d;
        }
        i = (i + count).min(n);
    }
    if i != n {
        return None;
    }
    if let Some(x) = stbl.get(b"ctts") {
        let (c, b) = table(x, 8)?;
        let mut i = 0;
        for k in 0..c {
            let (count, o) = (u32_at(b, k * 8)? as usize, u32_at(b, k * 8 + 4)? as i32);
            v.iter_mut().skip(i).take(count).for_each(|s| s.pts = s.dts + o as i64);
            i = (i + count).min(n);
        }
    }
    if let Some(x) = stbl.get(b"stss") {
        let (c, b) = table(x, 4)?;
        v.iter_mut().for_each(|s| s.sync = false);
        for k in 0..c {
            v.get_mut((u32_at(b, k * 4)? as usize).checked_sub(1)?)?.sync = true;
        }
    }
    Some(v)
}
/// (media time shown first, movie time it is shown at); None: edits that are more than a beginning.
fn beginning(trak: &Node) -> Option<(i64, i64)> {
    let Some(e) = trak.at(&[b"edts", b"elst"]) else { return Some((0, 0)) };
    let v1 = *e.data.first()? == 1;
    let (n, b) = table(e, if v1 { 20 } else { 12 })?;
    let mut delay = 0i64;
    let mut start = None;
    for i in 0..n {
        let (dur, at, rate) = if v1 {
            (u64_at(b, i * 20)? as i64, u64_at(b, i * 20 + 8)? as i64, u32_at(b, i * 20 + 16)?)
        } else {
            (u32_at(b, i * 12)? as i64, u32_at(b, i * 12 + 4)? as i32 as i64, u32_at(b, i * 12 + 8)?)
        };
        match (at, start) {
            (-1, None) => delay += dur,
            (at, None) if at >= 0 && rate == 0x0001_0000 => start = Some(at),
            _ => return None,
        }
    }
    Some((start.unwrap_or(0), delay))
}
fn open(path: &Path) -> Result<Option<Movie>> {
    let (file, _) = pn_base::bounded::open(path).map_err(|e| anyhow!("{}: {}", path.display(), crate::walk::why(&e)))?;
    let len = file.metadata()?.len();
    let (mut at, mut ftyp, mut moov, mut other, mut media) = (0u64, None, None, vec![], false);
    let mut n = 0;
    while at + 8 <= len {
        n += 1;
        if n > 100_000 {
            return Ok(None);
        }
        let mut h = [0u8; 16];
        let k = (len - at).min(16) as usize;
        file.read_exact_at(&mut h[..k], at)?;
        let mut size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        let kind: [u8; 4] = [h[4], h[5], h[6], h[7]];
        match size {
            0 => size = len - at,
            1 if k == 16 => size = u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]]),
            _ => {}
        }
        if size < 8 || at.checked_add(size).is_none_or(|e| e > len) {
            return Ok(None);
        }
        let whole = |max: u64| -> Result<Option<Vec<u8>>> {
            if size > max {
                return Ok(None);
            }
            let mut b = vec![0; size as usize];
            file.read_exact_at(&mut b, at)?;
            Ok(Some(b))
        };
        match &kind {
            b"ftyp" => ftyp = whole(1 << 16)?,
            b"moov" => moov = whole(MAX_MOOV)?,
            b"mdat" => media = true,
            b"moof" | b"mfra" | b"styp" | b"sidx" => return Ok(None),
            b"free" | b"skip" | b"wide" => {}
            _ => match whole(64 << 20)? {
                Some(b) => other.push(b),
                None => return Ok(None),
            },
        }
        at += size;
    }
    let (Some(m), true) = (moov, media) else { return Ok(None) };
    let Some(moov) = parse(&m, 0).and_then(|v| v.into_iter().next()) else { return Ok(None) };
    let scale = moov.get(b"mvhd").and_then(|h| u32_at(&h.data, if h.data.first() == Some(&1) { 20 } else { 12 })).unwrap_or(0) as i64;
    if scale <= 0 || moov.get(b"mvex").is_some() {
        return Ok(None);
    }
    let mut tracks = vec![];
    for (index, t) in moov.kids.iter().enumerate().filter(|(_, k)| k.kind == *b"trak") {
        let Some(x) = track(index, t) else { return Ok(None) };
        tracks.push(x);
    }
    Ok(Some(Movie { file, ftyp: ftyp.unwrap_or_default(), other, moov, scale, tracks }))
}
fn track(index: usize, t: &Node) -> Option<Track> {
    let mdhd = t.at(&[b"mdia", b"mdhd"])?;
    let scale = u32_at(&mdhd.data, if mdhd.data.first() == Some(&1) { 20 } else { 12 })? as i64;
    let handler: [u8; 4] = t.at(&[b"mdia", b"hdlr"])?.data.get(8..12)?.try_into().ok()?;
    let stbl = t.at(&[b"mdia", b"minf", b"stbl"])?;
    // encrypted, or with tables that this does not know how to cut
    if scale <= 0 || [b"saiz", b"saio", b"subs", b"stz2"].iter().any(|k| stbl.get(k).is_some()) {
        return None;
    }
    let samples = samples(stbl)?;
    let (start, delay) = beginning(t)?;
    let stsd = stbl.get(b"stsd")?;
    let codec = stsd.data.get(12..16)?;
    let pcm = [b"sowt", b"twos", b"in24", b"in32", b"fl32", b"fl64", b"lpcm", b"raw ", b"NONE", b"ulaw", b"alaw", b"ipcm", b"fpcm"].iter().any(|k| codec == *k);
    let tmcd = (codec == b"tmcd").then(|| Some((u32_at(&stsd.data, 32)? as i64, u32_at(&stsd.data, 36)? as i64))).flatten();
    if codec == b"tmcd" && tmcd.is_none_or(|t| t.0 <= 0 || t.1 <= 0) {
        return None;
    }
    Some(Track { index, handler, scale, samples, start, delay, packed_sound: handler == *b"soun" && !pcm, tmcd })
}
impl Movie {
    /// When a sample is shown, in flicks of movie time.
    fn shown(&self, t: &Track, pts: i64) -> Time {
        Time::from_scale(pts - t.start, t.scale) + Time::from_scale(t.delay, self.scale)
    }
    fn media_time(&self, t: &Track, at: Time) -> i64 {
        (at - Time::from_scale(t.delay, self.scale)).to_scale(t.scale) + t.start
    }
    fn picture(&self) -> Option<&Track> {
        self.tracks.iter().find(|t| t.handler == *b"vide" && !t.samples.is_empty())
    }
    fn end(&self) -> Time {
        self.tracks.iter().filter(|t| t.handler == *b"vide" || t.handler == *b"soun").flat_map(|t| t.samples.iter().map(|s| self.shown(t, s.pts + s.dur)).max()).max().unwrap_or_default()
    }
    /// The part around [a, b) that can be cut out, and the samples of the picture in it.
    fn part(&self, a: Time, b: Time) -> Option<(Time, Time)> {
        let Some(v) = self.picture() else {
            // sound alone: whole samples
            let t = self.tracks.iter().find(|t| t.handler == *b"soun")?;
            let f = |x: Time, up: bool| {
                let m = self.media_time(t, x);
                let s = t.samples.partition_point(|s| if up { s.dts < m } else { s.dts <= m });
                let i = if up { s } else { s.saturating_sub(1) };
                t.samples.get(i).map_or(self.end(), |s| self.shown(t, s.dts))
            };
            return Some((f(a.max(Time::ZERO), false).max(Time::ZERO), f(b, true)));
        };
        let (ma, mb) = (self.media_time(v, a.max(Time::ZERO)), self.media_time(v, b));
        // the picture that is shown at a, and the last one before it that stands alone
        let shown = v.samples.iter().filter(|s| s.pts <= ma && s.pts >= v.start).max_by_key(|s| s.pts).or_else(|| v.samples.iter().min_by_key(|s| s.pts))?.pts;
        let first = v.samples.iter().filter(|s| s.sync && s.pts <= shown).max_by_key(|s| s.pts)?;
        let from = first.pts.max(v.start);
        let i = v.samples.iter().position(|s| s.dts == first.dts)?;
        let j = v.samples.iter().rposition(|s| s.pts < mb)?;
        let to = v.samples[j + 1..].iter().map(|s| s.pts).min().unwrap_or(i64::MAX).min(v.samples[i..=j].iter().map(|s| s.pts + s.dur).max()?);
        Some((self.shown(v, from), self.shown(v, to)))
    }
    /// Samples of a track that [a, b) needs.
    fn range(&self, t: &Track, a: Time, b: Time) -> (usize, usize) {
        let (ma, mb) = (self.media_time(t, a), self.media_time(t, b));
        if t.pictures() {
            let i = t.samples.iter().enumerate().filter(|(_, s)| s.sync && s.pts <= ma).max_by_key(|(_, s)| s.pts).map_or(0, |x| x.0);
            let j = t.samples.iter().rposition(|s| s.pts < mb).map_or(i, |j| j + 1);
            return (i, j.max(i));
        }
        let mut i = t.samples.partition_point(|s| s.dts + s.dur.max(1) <= ma);
        if t.packed_sound {
            i = i.saturating_sub(PREROLL);
        }
        // (a scene of sound says which packets stand alone)
        while i > 0 && t.samples.get(i).is_some_and(|s| !s.sync) {
            i -= 1
        }
        let j = t.samples.partition_point(|s| s.dts < mb);
        (i.min(j), j)
    }
}
/// The part of a movie that holds all `ranges` and can be cut out of it; None when the file has to be copied as a whole, or almost.
pub fn plan(path: &Path, ranges: &[(Time, Time)]) -> Result<Option<(Time, Time)>> {
    Ok(planned(path, ranges)?.ok())
}
/// The same, or why the file is copied whole, in words.
pub fn planned(path: &Path, ranges: &[(Time, Time)]) -> Result<std::result::Result<(Time, Time), String>> {
    let (Some(a), Some(b)) = (ranges.iter().map(|r| r.0).min(), ranges.iter().map(|r| r.1).max()) else { return Ok(Err("nothing of it is used".into())) };
    let ext = file_ext(&path.to_string_lossy());
    match ext.as_str() {
        "mxf" => return mxf_plan(path, (a, b)),
        "avi" => return avi::plan(path, (a, b)),
        "mkv" | "webm" => return mkv::plan(path, (a, b)),
        "mov" | "mp4" | "m4v" | "qt" | "m4a" => {}
        _ => return Ok(Err(format!("{} files are copied whole; QuickTime, MP4, MXF, AVI, Matroska and runs of numbered pictures are cut", ext.to_uppercase()))),
    }
    let Some(m) = open(path)? else { return Ok(Err("its tables are in pieces, as in a fragmented movie, or damaged: it is copied whole".into())) };
    let Some((from, to)) = m.part(a, b) else { return Ok(Err("its pictures cannot be cut apart there without decoding: it is copied whole".into())) };
    let worth = (to - from).secs() < m.end().secs() * WORTH;
    if !worth {
        return Ok(Err("what is used, with what its pictures depend on, is nearly all of it: it is copied whole".into()));
    }
    Ok(if from < to && from <= a.max(Time::ZERO) && from.0 >= 0 { Ok((from, to)) } else { Err("its pictures cannot be cut apart there without decoding: it is copied whole".into()) })
}
// ------------------------------------------------------------------ MXF
/// The edit rate of an MXF file that can be cut, as a rate of frames.
fn mxf_rate(path: &Path) -> Result<std::result::Result<(FrameRate, u64), String>> {
    let c = match pn_mxf::cut::cuttable(path).map_err(|e| anyhow!("{}: {e}", path.display()))? {
        Ok(c) => c,
        Err(why) => return Ok(Err(format!("{why}: it is copied whole"))),
    };
    let r = FrameRate::new(i32::try_from(c.rate.num).unwrap_or(0), i32::try_from(c.rate.den).unwrap_or(0));
    Ok(if r.num > 0 && r.den > 0 { Ok((r, c.units)) } else { Err("it does not say its edit rate: it is copied whole".into()) })
}
/// Whole edit units of an MXF file that hold [a, b).
fn mxf_plan(path: &Path, (a, b): (Time, Time)) -> Result<std::result::Result<(Time, Time), String>> {
    let (r, units) = match mxf_rate(path)? {
        Ok(x) => x,
        Err(why) => return Ok(Err(why)),
    };
    let all = units as i64;
    let x = r.to_frame(a.max(Time::ZERO)).clamp(0, all);
    let y = (r.to_frame(b - Time(1)) + 1).clamp(x, all);
    if (y - x) as f64 > all as f64 * WORTH {
        return Ok(Err("what is used is nearly all of it: it is copied whole".into()));
    }
    Ok(if x < y { Ok((r.from_frame(x), r.from_frame(y))) } else { Err("nothing of it is used".into()) })
}
fn mxf_write(src: &Path, dst: &Path, (from, to): (Time, Time), step: &mut dyn FnMut(f64) -> Result<()>) -> Result<()> {
    let (r, _) = mxf_rate(src)?.map_err(|why| anyhow!("{} cannot be cut: {why}", src.display()))?;
    let units = r.to_frame_round(from).max(0) as u64..r.to_frame_round(to).max(0) as u64;
    pn_mxf::cut::cut(src, dst, units, &mut |f| step(f).map_err(|e| std::io::Error::other(format!("{e:#}")))).map_err(|e| anyhow!("{e}"))
}
// ------------------------------------------------------------------ runs of pictures
/// A run of numbered pictures cut to a part: the files of it that are there, the number of its first picture, how many pictures it has.
#[derive(Clone, Debug, PartialEq)]
pub struct RunPart {
    pub files: Vec<std::path::PathBuf>,
    pub first: i64,
    pub frames: u32,
}
/// The part of a run of numbered pictures that holds [a, b): whole pictures, beginning with one that is there (where one is missing, the one before it is shown). None: it is no
/// run, or the part is almost all of it.
pub fn run_plan(m: &pn_model::MediaItem, (a, b): (Time, Time)) -> Option<(Time, Time)> {
    let (pn_model::Pictures::Run { first, frames, .. }, Some(r)) = (m.pictures(), m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0)) else { return None };
    let n = numbered::Numbered::any(Path::new(&m.path))?;
    let all = frames as i64;
    let mut x = r.to_frame(a.max(Time::ZERO)).clamp(0, all);
    let y = (r.to_frame(b - Time(1)) + 1).clamp(x, all);
    while x > 0 && !n.has(first + x) {
        x -= 1
    }
    ((y - x) as f64 <= all as f64 * WORTH && x < y).then(|| (r.from_frame(x), r.from_frame(y)))
}
/// What `run_plan` gave, as files.
pub fn run_part(m: &pn_model::MediaItem, (a, b): (Time, Time)) -> Option<RunPart> {
    let (pn_model::Pictures::Run { first, .. }, Some(r)) = (m.pictures(), m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0)) else { return None };
    let n = numbered::Numbered::any(Path::new(&m.path))?;
    let (x, y) = (r.to_frame_round(a), r.to_frame_round(b));
    let files = (first + x..first + y).filter(|k| n.has(*k)).map(|k| n.path(k)).collect();
    Some(RunPart { files, first: first + x, frames: u32::try_from(y - x).ok()? })
}
// ------------------------------------------------------------------ writing
fn runs<T: PartialEq + Copy>(v: impl Iterator<Item = T>) -> Vec<(u32, T)> {
    let mut out: Vec<(u32, T)> = vec![];
    for x in v {
        match out.last_mut() {
            Some(l) if l.1 == x => l.0 += 1,
            _ => out.push((1, x)),
        }
    }
    out
}
fn full(version: u8, rows: usize, body: impl Iterator<Item = u32>) -> Vec<u8> {
    let mut v = vec![version, 0, 0, 0];
    v.extend((rows as u32).to_be_bytes());
    body.for_each(|x| v.extend(x.to_be_bytes()));
    v
}
/// Cuts sample-to-group runs.
fn group_runs(d: &[u8], first: usize, last: usize) -> Option<Vec<u8>> {
    let v1 = *d.first()? == 1;
    let head = if v1 { 12 } else { 8 };
    let n = u32_at(d, head)? as usize;
    let mut rows: Vec<(u32, u32)> = vec![];
    let mut at = 0usize;
    for i in 0..n {
        let (c, g) = (u32_at(d, head + 4 + i * 8)? as usize, u32_at(d, head + 8 + i * 8)?);
        let (a, b) = (at.max(first), (at + c).min(last));
        if a < b {
            rows.push(((b - a) as u32, g));
        }
        at += c;
    }
    let mut out = d.get(..head)?.to_vec();
    out.extend((rows.len() as u32).to_be_bytes());
    rows.iter().for_each(|r| {
        out.extend(r.0.to_be_bytes());
        out.extend(r.1.to_be_bytes());
    });
    Some(out)
}
fn set_times(d: &mut [u8], v0: usize, v1: usize, value: u64) {
    if d.first() == Some(&1) {
        if let Some(b) = d.get_mut(v1..v1 + 8) {
            b.copy_from_slice(&value.to_be_bytes());
        }
    } else if let Some(b) = d.get_mut(v0..v0 + 4) {
        b.copy_from_slice(&(value.min(u32::MAX as u64 - 1) as u32).to_be_bytes());
    }
}
/// Writes the part [from, to) of a movie, as `plan` gave it, into a new file. `step` is told how much is done and may stop it.
pub fn write(src: &Path, dst: &Path, part: (Time, Time), step: &mut dyn FnMut(f64) -> Result<()>) -> Result<()> {
    match file_ext(&src.to_string_lossy()).as_str() {
        "mxf" => return mxf_write(src, dst, part, step),
        "avi" => return avi::write(src, dst, part, step),
        "mkv" | "webm" => return mkv::write(src, dst, part, step),
        _ => {}
    }
    let m = open(src)?.with_context(|| format!("{} cannot be cut without decoding it", src.display()))?;
    let (from, to) = part;
    ensure!(from < to, "the part is empty");
    let out = Output::create(dst, Taken::Fail)?;
    let say = || format!("cannot write {}", dst.display());
    let mut at = 0u64;
    let put = |b: &[u8], at: &mut u64| -> Result<()> {
        out.write_all_at(b, *at).with_context(say)?;
        *at += b.len() as u64;
        Ok(())
    };
    put(&m.ftyp, &mut at)?;
    for o in &m.other {
        put(o, &mut at)?;
    }
    // the media box: its size is filled in at the end
    let media_at = at;
    put(&[0, 0, 0, 1, b'm', b'd', b'a', b't', 0, 0, 0, 0, 0, 0, 0, 0], &mut at)?;
    // pieces of chunks in the order of the file: the interleaving stays
    struct Piece {
        track: usize,
        first: usize,
        last: usize,
        at: u64,
        bytes: u64,
    }
    let ranges: Vec<(usize, usize)> = m.tracks.iter().map(|t| m.range(t, from, to)).collect();
    let mut pieces: Vec<Piece> = vec![];
    for (k, t) in m.tracks.iter().enumerate() {
        let (a, b) = ranges[k];
        let mut i = a;
        while i < b {
            let mut j = i + 1;
            let mut bytes = t.samples[i].size as u64;
            while j < b && t.samples[j].chunk == t.samples[i].chunk {
                bytes += t.samples[j].size as u64;
                j += 1;
            }
            pieces.push(Piece { track: k, first: i, last: j, at: t.samples[i].at, bytes });
            i = j;
        }
    }
    pieces.sort_by_key(|p| p.at);
    let total: u64 = pieces.iter().map(|p| p.bytes).sum();
    let mut chunks: Vec<Vec<(u64, u32, u32)>> = m.tracks.iter().map(|_| vec![]).collect();
    let mut done = 0u64;
    let mut buf = vec![0u8; 4 << 20];
    for p in &pieces {
        let t = &m.tracks[p.track];
        chunks[p.track].push((at, (p.last - p.first) as u32, t.samples[p.first].desc));
        if let (Some((per_s, per_frame)), true) = (t.tmcd, p.first == ranges[p.track].0) {
            // the counter goes on where the part begins
            let s = t.samples[p.first];
            ensure!(s.size == 4 || s.size == 8, "the timecode of {} is of a kind that cannot be cut", src.display());
            let mut b = vec![0u8; p.bytes as usize];
            m.file.read_exact_at(&mut b, p.at)?;
            let into = (from - m.shown(t, s.pts)).max(Time::ZERO);
            let frames = mul_div(into.0, per_s, FLICKS.saturating_mul(per_frame));
            if s.size == 4 {
                let v = u32_at(&b, 0).unwrap_or(0).wrapping_add(frames as u32);
                b[..4].copy_from_slice(&v.to_be_bytes());
            } else {
                let v = u64_at(&b, 0).unwrap_or(0).wrapping_add(frames as u64);
                b[..8].copy_from_slice(&v.to_be_bytes());
            }
            put(&b, &mut at)?;
            done += p.bytes;
            continue;
        }
        let (mut left, mut read) = (p.bytes, p.at);
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            m.file.read_exact_at(&mut buf[..n], read).with_context(|| format!("cannot read {}", src.display()))?;
            put(&buf[..n], &mut at)?;
            (left, read, done) = (left - n as u64, read + n as u64, done + n as u64);
            step(done as f64 / total.max(1) as f64)?;
        }
    }
    let size = at - media_at;
    out.write_all_at(&size.to_be_bytes(), media_at + 8).with_context(say)?;
    let mut moov = m.moov.clone();
    let movie_len = (to - from).to_scale(m.scale).max(1);
    for (k, t) in m.tracks.iter().enumerate() {
        let (a, b) = ranges[k];
        tables(&mut moov.kids[t.index], t, &m, (a, b), &chunks[k], from, movie_len).with_context(|| format!("the tables of {} cannot be cut", src.display()))?;
    }
    // tracks that have nothing in the part are left out
    let empty: Vec<usize> = m.tracks.iter().zip(&ranges).filter(|(_, r)| r.0 == r.1).map(|(t, _)| t.index).collect();
    let mut i = 0;
    moov.kids.retain(|_| {
        i += 1;
        !empty.contains(&(i - 1))
    });
    if let Some(h) = moov.get_mut(b"mvhd") {
        set_times(&mut h.data, 16, 24, movie_len as u64);
    }
    let mut b = vec![];
    moov.write(&mut b);
    put(&b, &mut at)?;
    out.commit()?;
    Ok(())
}
fn tables(trak: &mut Node, t: &Track, m: &Movie, (a, b): (usize, usize), chunks: &[(u64, u32, u32)], from: Time, movie_len: i64) -> Option<()> {
    let mut s = t.samples[a..b].to_vec();
    if s.is_empty() {
        return Some(());
    }
    if t.tmcd.is_some() {
        // the counter was set on (`write`): what is left of its first stretch
        let into = (m.media_time(t, from) - s[0].dts).clamp(0, s[0].dur - 1);
        s[0].dts += into;
        s[0].pts += into;
        s[0].dur -= into;
    }
    let s = &s[..];
    let first = s[0];
    let len: i64 = s.iter().map(|x| x.dur).sum();
    if let Some(h) = trak.get_mut(b"tkhd") {
        set_times(&mut h.data, 20, 28, movie_len as u64);
    }
    // times of the part begin with its first packet; what comes before the part is there for decoding only
    let media_start = (m.media_time(t, from) - first.dts).max(0);
    let delay = if t.pictures() || t.handler == *b"soun" { (m.shown(t, first.pts) - from).max(Time::ZERO).to_scale(m.scale) } else { 0 };
    let media_start = if delay > 0 { first.pts - first.dts } else { media_start };
    let mut rows: Vec<(i64, i64)> = vec![];
    if delay > 0 {
        rows.push((delay, -1));
    }
    rows.push(((movie_len - delay).max(1), media_start));
    let mut e = vec![1u8, 0, 0, 0];
    e.extend((rows.len() as u32).to_be_bytes());
    for (d, at) in rows {
        e.extend(d.to_be_bytes());
        e.extend(at.to_be_bytes());
        e.extend(0x0001_0000u32.to_be_bytes());
    }
    let edts = Node { kind: *b"edts", data: vec![], kids: vec![Node::leaf(b"elst", e)] };
    match trak.kids.iter().position(|k| k.kind == *b"edts") {
        Some(i) => trak.kids[i] = edts,
        None => {
            let i = trak.kids.iter().position(|k| k.kind == *b"tkhd").map_or(0, |i| i + 1);
            trak.kids.insert(i, edts);
        }
    }
    let mdia = trak.get_mut(b"mdia")?;
    if let Some(h) = mdia.get_mut(b"mdhd") {
        set_times(&mut h.data, 16, 24, len as u64);
    }
    let stbl = mdia.get_mut(b"minf")?.get_mut(b"stbl")?;
    let r = runs(s.iter().map(|x| x.dur as u32));
    stbl.set(b"stts", Some(full(0, r.len(), r.iter().flat_map(|x| [x.0, x.1]))));
    if let Some(c) = stbl.get(b"ctts") {
        let v = c.data[0];
        let r = runs(s.iter().map(|x| (x.pts - x.dts) as i32 as u32));
        let d = full(v, r.len(), r.iter().flat_map(|x| [x.0, x.1]));
        stbl.set(b"ctts", Some(d));
    }
    if stbl.get(b"stss").is_some() {
        let r: Vec<u32> = s.iter().enumerate().filter(|x| x.1.sync).map(|x| x.0 as u32 + 1).collect();
        stbl.set(b"stss", Some(full(0, r.len(), r.into_iter())));
    }
    // partial sync samples, priorities and padding say nothing that decoding needs
    for k in [b"stps", b"stdp", b"padb", b"stsh"] {
        stbl.set(k, None);
    }
    if let Some(d) = stbl.get(b"sdtp").map(|d| d.data.clone()) {
        let cut = d.get(4 + a..4 + b).map(|x| [&d[..4], x].concat());
        stbl.set(b"sdtp", cut);
    }
    for k in stbl.kids.iter_mut().filter(|k| k.kind == *b"sbgp") {
        k.data = group_runs(&k.data, a, b)?;
    }
    let fixed = s.iter().all(|x| x.size == first.size) && u32_at(&stbl.get(b"stsz")?.data, 4)? != 0;
    let mut z = vec![0u8; 4];
    z.extend(if fixed { first.size } else { 0 }.to_be_bytes());
    z.extend((s.len() as u32).to_be_bytes());
    if !fixed {
        s.iter().for_each(|x| z.extend(x.size.to_be_bytes()));
    }
    stbl.set(b"stsz", Some(z));
    let mut rows: Vec<(u32, u32, u32)> = vec![];
    for (i, c) in chunks.iter().enumerate() {
        if rows.last().is_none_or(|l| (l.1, l.2) != (c.1, c.2)) {
            rows.push((i as u32 + 1, c.1, c.2));
        }
    }
    stbl.set(b"stsc", Some(full(0, rows.len(), rows.iter().flat_map(|r| [r.0, r.1, r.2]))));
    let far = chunks.iter().any(|c| c.0 > u32::MAX as u64);
    stbl.set(b"stco", (!far).then(|| full(0, chunks.len(), chunks.iter().map(|c| c.0 as u32))));
    stbl.set(b"co64", far.then(|| full(0, chunks.len(), chunks.iter().flat_map(|c| [(c.0 >> 32) as u32, c.0 as u32]))));
    Some(())
}
