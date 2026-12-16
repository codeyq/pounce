//! Parts of Matroska (and WebM) files without decoding: the blocks of the pictures of the part are copied as they are, sound in PCM is cut at the
//! sample that belongs to the first picture and at the one behind the last, clusters, cues and the information of the segment are written anew;
//! its tracks, tags (but those that count what the whole holds) and attachments stay. Only where every picture of the part is whole by itself (the
//! key flags of its blocks, as Pounce reads them) and Pounce reads every block as it lies; else the file is copied whole, and why is said.
//!
//! Written from IETF RFC 8794, EBML (variable-size integers 4, element IDs 5, data sizes and the unknown size 6, unsigned integers and floats 7) and
//! RFC 9559, Matroska (the Segment and its top-level elements 4.5 and 5.1: SeekHead 5.1.1 with Seek, SeekID and SeekPosition counted from the data of
//! the Segment; Info 5.1.2 with TimestampScale and Duration; Cluster 5.1.3 with Timestamp, SimpleBlock and BlockGroup, Block, BlockDuration and
//! ReferenceBlock; Tracks 5.1.4; Cues 5.1.5 with CueTime, CueTrack, CueClusterPosition and CueRelativePosition; Attachments, Chapters and Tags
//! 5.1.6 to 5.1.8; the structure of blocks 10.1 and 10.2: track number, timestamp relative to that of the cluster as a signed 16-bit integer, the
//! flags of key frames and lacing; timestamps 11).
use pn_base::*;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

const EBML: u32 = 0x1a45_dfa3;
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114d_9b74;
const INFO: u32 = 0x1549_a966;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
const CUES: u32 = 0x1c53_bb6b;
const CHAPTERS: u32 = 0x1043_a770;
const TAGS: u32 = 0x1254_c367;
const ATTACHMENTS: u32 = 0x1941_a469;
const VOID: u32 = 0xec;
const CRC: u32 = 0xbf;
/// Lists that are read whole (Info, Tracks, Tags) are shorter than this; attachments are copied up to the second.
const HEAD_MAX: u64 = 16 << 20;
const ATTACHED_MAX: u64 = 64 << 20;
/// Elements of the segment, and blocks: more is damage.
const MAX_ELEMENTS: usize = 40_000_000;

const DAMAGED: &str = "parts of it are damaged or missing";
const OTHER: &str = "it has other streams besides its pictures and its sound";
const DEPEND: &str = "its pictures there are not each whole by themselves";
type Why<T> = std::result::Result<T, String>;

/// A variable-size integer (RFC 8794 4): (value, length); `keep` leaves the marker in, as element IDs have it; all ones is the unknown size.
fn vint(b: &[u8], keep: bool) -> Option<(u64, usize)> {
    let f = *b.first()?;
    let n = f.leading_zeros() as usize + 1;
    if n > 8 || b.len() < n {
        return None;
    }
    let mut v = if keep { f as u64 } else { (f as u64) & (0xff >> n) };
    for x in &b[1..n] {
        v = v << 8 | *x as u64;
    }
    if !keep && v == (1u64 << (7 * n)) - 1 {
        v = u64::MAX;
    }
    Some((v, n))
}
fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |a, x| a << 8 | *x as u64)
}
#[derive(Copy, Clone, Debug)]
struct El {
    id: u32,
    /// Where its ID is, where its data are and how many (u64::MAX: unknown).
    start: u64,
    at: u64,
    len: u64,
}
impl El {
    fn end(&self) -> u64 {
        self.at.saturating_add(self.len)
    }
}
fn el(b: &[u8], pos: u64) -> Option<El> {
    let (id, n) = vint(b, true)?;
    let (len, k) = vint(b.get(n..)?, false)?;
    (n <= 4).then_some(El { id: id as u32, start: pos, at: pos + (n + k) as u64, len })
}
/// Children of an element held in memory: (id, data, the whole element).
fn kids(mut b: &[u8]) -> Vec<(u32, &[u8], &[u8])> {
    let mut v = vec![];
    while let Some(e) = el(b, 0) {
        let a = e.at as usize;
        let Some(end) = e.len.checked_add(a as u64).filter(|x| *x <= b.len() as u64) else { break };
        v.push((e.id, &b[a..end as usize], &b[..end as usize]));
        b = &b[end as usize..];
    }
    v
}
fn kid(d: &[u8], id: u32) -> Option<&[u8]> {
    kids(d).into_iter().find(|k| k.0 == id).map(|k| k.1)
}
// ------------------------------------------------------------------ writing elements
fn id_bytes(id: u32) -> Vec<u8> {
    let b = id.to_be_bytes();
    b[(id.leading_zeros() / 8) as usize..].to_vec()
}
/// The shortest size that holds `n` (all ones is reserved for the unknown size).
fn size(n: u64) -> Vec<u8> {
    let k = (1..=8).find(|k| n < (1u64 << (7 * k)) - 1).unwrap_or(8);
    let mut v = n.to_be_bytes()[8 - k..].to_vec();
    v[0] |= 0x80 >> (k - 1);
    v
}
/// A size of eight bytes, for what is filled in later.
fn size8(n: u64) -> [u8; 8] {
    let mut v = n.to_be_bytes();
    v[0] = 0x01;
    v
}
fn element(id: u32, d: &[u8]) -> Vec<u8> {
    [id_bytes(id), size(d.len() as u64), d.to_vec()].concat()
}
fn unsigned(id: u32, v: u64) -> Vec<u8> {
    let b = v.to_be_bytes();
    let skip = (v.leading_zeros() / 8).min(7) as usize;
    element(id, &b[skip..])
}

// ------------------------------------------------------------------ reading
/// A block as it lies: of which track, its timestamp in units of the segment, flags, whether it is laced, where its data are and how many; of a
/// group: whether it refers to others or carries more than its data.
#[derive(Clone, Copy, Debug)]
struct Blk {
    track: u64,
    ts: i64,
    flags: u8,
    laced: bool,
    at: u64,
    len: u64,
    refs: bool,
    more: bool,
}
struct Mkv {
    file: File,
    len: u64,
    header: Vec<u8>,
    info: Vec<u8>,
    tracks: Vec<u8>,
    tags: Option<Vec<u8>>,
    attachments: Option<Vec<u8>>,
    /// TimestampScale: nanoseconds a unit.
    scale: i64,
    /// Track numbers, by the place of their entries.
    numbers: Vec<Option<u64>>,
    blocks: Vec<Blk>,
}
impl Mkv {
    fn read(&self, at: u64, n: u64) -> Result<Vec<u8>> {
        let n = n.min(self.len.saturating_sub(at));
        let mut b = vec![0; n as usize];
        self.file.read_exact_at(&mut b, at)?;
        Ok(b)
    }
    fn el_at(&self, pos: u64) -> Result<Option<El>> {
        Ok(el(&self.read(pos, 12)?, pos))
    }
    fn open(path: &Path) -> Result<Why<Mkv>> {
        let (file, len) = pn_base::bounded::open(path).map_err(|e| anyhow!("{}: {}", path.display(), crate::walk::why(&e)))?;
        let mut m = Mkv {
            file,
            len,
            header: vec![],
            info: vec![],
            tracks: vec![],
            tags: None,
            attachments: None,
            scale: 1_000_000,
            numbers: vec![],
            blocks: vec![],
        };
        let Some(head) = m.el_at(0)?.filter(|e| e.id == EBML && e.len < 4096) else { return Ok(Err(DAMAGED.into())) };
        m.header = m.read(0, head.end())?;
        let Some(seg) = m.el_at(head.end())?.filter(|e| e.id == SEGMENT) else { return Ok(Err(DAMAGED.into())) };
        let seg_end = if seg.len == u64::MAX { len } else { seg.end() };
        if seg_end > len {
            return Ok(Err(DAMAGED.into()));
        }
        let mut clusters = vec![];
        let mut pos = seg.at;
        for _ in 0..MAX_ELEMENTS {
            if pos >= seg_end {
                break;
            }
            let Some(e) = m.el_at(pos)? else { return Ok(Err(DAMAGED.into())) };
            if e.id == CLUSTER {
                let end = if e.len == u64::MAX { m.unknown_end(e.at, seg_end)? } else { e.end() };
                if end > seg_end {
                    return Ok(Err(DAMAGED.into()));
                }
                clusters.push((e.at, end));
                pos = end;
                continue;
            }
            if e.len == u64::MAX || e.end() > seg_end {
                return Ok(Err(DAMAGED.into()));
            }
            let whole = |max: u64| -> Result<Option<Vec<u8>>> {
                if e.end() - e.start > max { Ok(None) } else { m.read(e.start, e.end() - e.start).map(Some) }
            };
            match e.id {
                INFO if m.info.is_empty() => m.info = m.read(e.at, e.len.min(HEAD_MAX))?,
                TRACKS if m.tracks.is_empty() => match whole(HEAD_MAX)? {
                    Some(b) => m.tracks = b,
                    None => return Ok(Err(DAMAGED.into())),
                },
                TAGS if m.tags.is_none() => m.tags = Some(m.read(e.at, e.len.min(HEAD_MAX))?),
                ATTACHMENTS if m.attachments.is_none() => match whole(ATTACHED_MAX)? {
                    Some(b) => m.attachments = Some(b),
                    None => return Ok(Err("it is written in a way that is not cut (attachments of many megabytes)".into())),
                },
                // (cues and the seek head are written anew; chapters would be at other times in the part)
                _ => {}
            }
            pos = e.end();
        }
        if m.info.is_empty() || m.tracks.is_empty() {
            return Ok(Err(DAMAGED.into()));
        }
        m.scale = kid(&m.info, 0x2a_d7b1).map(uint).unwrap_or(1_000_000).clamp(1, 1_000_000_000) as i64;
        let tracks = kids(&m.tracks).into_iter().next().map(|k| k.1.to_vec()).unwrap_or_default();
        m.numbers = kids(&tracks).into_iter().filter(|k| k.0 == 0xae).take(128).map(|k| kid(k.1, 0xd7).map(uint)).collect();
        for (at, end) in clusters {
            if let Err(why) = m.cluster(at, end)? {
                return Ok(Err(why));
            }
        }
        Ok(Ok(m))
    }
    /// A cluster of unknown size ends where the next element of the segment begins.
    fn unknown_end(&self, at: u64, limit: u64) -> Result<u64> {
        let mut p = at;
        for _ in 0..MAX_ELEMENTS {
            match self.el_at(p)? {
                Some(e) if p < limit && [CLUSTER, CUES, TAGS, INFO, TRACKS, CHAPTERS, ATTACHMENTS, SEEK_HEAD].contains(&e.id) => {
                    return Ok(p);
                }
                Some(e) if p < limit && e.len != u64::MAX => p = e.end().max(p + 2),
                _ => return Ok(p.min(limit)),
            }
        }
        Ok(p.min(limit))
    }
    fn cluster(&mut self, at: u64, end: u64) -> Result<Why<()>> {
        let (mut ts, mut pos) = (0i64, at);
        while pos < end {
            let Some(e) = self.el_at(pos)? else { return Ok(Err(DAMAGED.into())) };
            if e.len == u64::MAX || e.end() > end {
                return Ok(Err(DAMAGED.into()));
            }
            match e.id {
                0xe7 if e.len <= 8 => ts = uint(&self.read(e.at, e.len)?).min(1 << 50) as i64,
                0xa3 => match self.block(e, ts, None)? {
                    Some(b) => self.blocks.push(b),
                    None => return Ok(Err(DAMAGED.into())),
                },
                0xa0 => {
                    let (mut b, mut refs, mut more) = (None, false, false);
                    let mut p = e.at;
                    while p < e.end() {
                        let Some(k) = self.el_at(p)?.filter(|k| k.len != u64::MAX && k.end() <= e.end()) else {
                            return Ok(Err(DAMAGED.into()));
                        };
                        match k.id {
                            0xa1 => b = Some(k),
                            0xfb => refs = true,
                            // BlockDuration is found again from the times; anything else (additions, padding of what is discarded) is no plain picture
                            0x9b | VOID | CRC => {}
                            _ => more = true,
                        }
                        p = k.end();
                    }
                    let Some(k) = b else { return Ok(Err(DAMAGED.into())) };
                    match self.block(k, ts, Some((refs, more)))? {
                        Some(b) => self.blocks.push(b),
                        None => return Ok(Err(DAMAGED.into())),
                    }
                }
                _ => {}
            }
            if self.blocks.len() > MAX_ELEMENTS {
                return Ok(Err(DAMAGED.into()));
            }
            pos = e.end();
        }
        Ok(Ok(()))
    }
    fn block(&self, e: El, ts: i64, group: Option<(bool, bool)>) -> Result<Option<Blk>> {
        let h = self.read(e.at, 12)?;
        let Some((track, n)) = vint(&h, false) else { return Ok(None) };
        let Some(t) = h.get(n..n + 3) else { return Ok(None) };
        let head = n as u64 + 3;
        if e.len < head {
            return Ok(None);
        }
        let (refs, more) = group.unwrap_or_default();
        let rel = i16::from_be_bytes([t[0], t[1]]) as i64;
        Ok(Some(Blk { track, ts: ts + rel, flags: t[2], laced: t[2] >> 1 & 3 != 0, at: e.at + head, len: e.len - head, refs, more }))
    }
}

// ------------------------------------------------------------------ what is cut
/// Sound in PCM as Pounce reads it: its track number, where it begins, samples a second, bytes of a sample of all channels, its blocks (offset,
/// first sample, samples).
struct Pcm {
    number: u64,
    start: Time,
    rate: i64,
    block: u64,
    blocks: Vec<(u64, i64, i64)>,
}
struct Look {
    number: u64,
    index: pn_demux::FrameIndex,
    /// The blocks of the pictures, by their samples.
    pictures: Vec<Blk>,
    sound: Vec<Pcm>,
}
/// The blocks of a track as they lie, and the samples that Pounce reads of it: one each, at the same place.
fn same(m: &Mkv, number: u64, t: &pn_demux::Track) -> Why<Vec<Blk>> {
    let b: Vec<Blk> = m.blocks.iter().filter(|b| b.track == number).copied().collect();
    if b.iter().any(|b| b.laced) {
        return Err("it is written in a way that is not cut (several frames to a block)".into());
    }
    if b.len() != t.samples.len() || b.iter().zip(t.samples.iter()).any(|(b, s)| b.at != s.offset || b.len != s.size as u64) {
        return Err(DAMAGED.into());
    }
    Ok(b)
}
fn look(m: &Mkv, c: &pn_demux::Container) -> Why<Look> {
    let mut seen = vec![];
    let (mut v, mut sound) = (None, vec![]);
    for t in &c.tracks {
        let number = (t.id as usize).checked_sub(1).and_then(|i| m.numbers.get(i)).copied().flatten().ok_or(DAMAGED)?;
        seen.push(number);
        if t.samples.is_empty() {
            continue;
        }
        match t.kind {
            pn_demux::Kind::Video => {
                if v.is_some() {
                    return Err(OTHER.into());
                }
                v = Some((number, t))
            }
            pn_demux::Kind::Audio => {
                let a = t.audio.as_ref().ok_or(DAMAGED)?;
                if t.codec != "pcm" || a.bytes_per_frame == 0 || t.atoms.iter().any(|a| a.0 == "content_encoding") {
                    let codec = if t.codec.is_empty() { "of a kind that is not read" } else { &t.codec };
                    return Err(format!("its sound is compressed ({codec}); sound is cut only where it is PCM"));
                }
                same(m, number, t)?;
                let blocks = t.samples.iter().map(|s| (s.offset, s.pts, s.dur as i64)).collect();
                sound.push(Pcm { number, start: t.start, rate: t.timescale, block: a.bytes_per_frame as u64, blocks })
            }
            _ => return Err(OTHER.into()),
        }
    }
    // (blocks of tracks that Pounce does not read)
    if m.blocks.iter().any(|b| !seen.contains(&b.track)) {
        return Err(OTHER.into());
    }
    let (number, t) = v.ok_or("none of its streams holds pictures")?;
    let pictures = same(m, number, t)?;
    Ok(Look { number, index: pn_demux::frame_index(t), pictures, sound })
}
impl Look {
    /// Frames x..y that hold [a, b), each whole by itself; and their times.
    fn frames(&self, (a, b): (Time, Time)) -> Why<(usize, usize, Time, Time)> {
        let f = &self.index.frames;
        let n = f.len();
        let x = self.index.at(a.max(Time::ZERO)).ok_or("none of its streams holds pictures")?;
        let y = f.partition_point(|f| f.1 < b).clamp(x + 1, n);
        if x >= n {
            return Err("nothing of it is used".into());
        }
        if (y - x) as f64 > n as f64 * super::WORTH {
            return Err("what is used is nearly all of it".into());
        }
        // in the order in which they are decoded, one after the other, each whole
        let first = f[x].0 as usize;
        for (k, g) in f[x..y].iter().enumerate() {
            let p = self.pictures.get(g.0 as usize).ok_or(DAMAGED)?;
            if g.0 as usize != first + k || p.refs || !self.keyed(g.0 as usize) {
                return Err(DEPEND.into());
            }
            if p.more {
                return Err("it is written in a way that is not cut (pictures with additions)".into());
            }
        }
        let end = if y < n { f[y].1 } else { f[n - 1].1 + f[n - 1].2 };
        Ok((x, y, f[x].1, end))
    }
    /// Pounce's own word on a picture: a key frame.
    fn keyed(&self, sample: usize) -> bool {
        self.index.syncs.binary_search(&(sample as u32)).is_ok()
    }
}
/// What is written of the part: blocks in the order of the file, with their new times.
#[derive(Clone, Copy)]
struct Out {
    track: u64,
    ts: i64,
    flags: u8,
    src: u64,
    len: u64,
    picture: bool,
}
fn outs(m: &Mkv, l: &Look, (x, y, from, to): (usize, usize, Time, Time)) -> Vec<Out> {
    let units = |t: Time| mul_div(t.0, 1_000_000_000, FLICKS.saturating_mul(m.scale));
    let mut v: Vec<(u64, Out)> = vec![];
    let f = &l.index.frames;
    let first = l.pictures[f[x].0 as usize].ts;
    for g in &f[x..y] {
        let b = l.pictures[g.0 as usize];
        v.push((b.at, Out { track: l.number, ts: b.ts - first, flags: 0x80 | b.flags & 0x08, src: b.at, len: b.len, picture: true }));
    }
    for p in &l.sound {
        let total = p.blocks.last().map_or(0, |b| b.1 + b.2);
        let at = |t: Time| mul_div((t - p.start).0, p.rate, FLICKS).clamp(0, total);
        let (p0, p1) = (at(from), at(to));
        for (src, s0, n) in &p.blocks {
            let (lo, hi) = ((*s0).max(p0), (s0 + n).min(p1));
            if lo < hi {
                let ts = units(p.start + Time::from_scale(lo, p.rate) - from).max(0);
                v.push((
                    *src,
                    Out {
                        track: p.number,
                        ts,
                        flags: 0x80,
                        src: src + (lo - s0) as u64 * p.block,
                        len: (hi - lo) as u64 * p.block,
                        picture: false,
                    },
                ));
            }
        }
    }
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn opened(path: &Path) -> Result<Why<(Mkv, Look)>> {
    let m = match Mkv::open(path)? {
        Ok(m) => m,
        Err(why) => return Ok(Err(why)),
    };
    let c = match pn_demux::open(path) {
        Ok(c) => c,
        Err(e) => return Ok(Err(format!("it cannot be read ({e:#})"))),
    };
    Ok(look(&m, &c).map(|l| (m, l)))
}
/// Whole frames of a Matroska file that hold [a, b), with its sound in step; or why it is copied whole.
pub(super) fn plan(path: &Path, w: (Time, Time)) -> Result<Why<(Time, Time)>> {
    let why = |w: String| Ok(Err(format!("{w}: it is copied whole")));
    let (_, l) = match opened(path) {
        Ok(Ok(x)) => x,
        Ok(Err(w)) => return why(w),
        Err(e) => return why(format!("it cannot be read ({e:#})")),
    };
    match l.frames(w) {
        Ok((_, _, from, to)) => Ok(Ok((from, to))),
        Err(w) => why(w),
    }
}
pub(super) fn write(src: &Path, dst: &Path, (from, to): (Time, Time), step: &mut dyn FnMut(f64) -> Result<()>) -> Result<()> {
    let cannot = |why: String| anyhow!("{} cannot be cut: {why}", src.display());
    let (m, l) = opened(src)?.map_err(cannot)?;
    let part = l.frames((from, to)).map_err(cannot)?;
    ensure!((part.2, part.3) == (from, to), "{} cannot be cut there: the part does not begin and end with its frames", src.display());
    let outs = outs(&m, &l, part);
    // the units of a second, and the clusters: a new one before a picture a second on, or where a time would not fit
    let second = (1_000_000_000 / m.scale).max(1);
    let mut clusters: Vec<(i64, std::ops::Range<usize>)> = vec![];
    for (k, o) in outs.iter().enumerate() {
        match clusters.last_mut() {
            Some((ts, r)) if !(o.picture && o.ts - *ts >= second) && (-32768..=32767).contains(&(o.ts - *ts)) => r.end = k + 1,
            _ => clusters.push((o.ts, k..k + 1)),
        }
    }
    // (a track number is a variable-size integer, as a size is)
    let track_vint = |n: u64| size(n);
    let block_len = |o: &Out| track_vint(o.track).len() as u64 + 3 + o.len;
    let block_el = |o: &Out| 1 + size(block_len(o)).len() as u64 + block_len(o);
    // the segment: seek head, information, tracks, tags, attachments, clusters, cues
    let mut info: Vec<u8> = kids(&m.info)
        .into_iter()
        .filter(|k| ![CRC, VOID, 0x4489, 0x73a4, 0x3c_b923, 0x3e_b923, 0x3c_83ab, 0x3e_83bb].contains(&k.0))
        .flat_map(|k| k.2.to_vec())
        .collect();
    let length = (to - from).secs() * 1e9 / m.scale as f64;
    info.extend(element(0x4489, &length.to_be_bytes()));
    let info = element(INFO, &info);
    let tags = m.tags.as_deref().map(counted_out).filter(|t| !t.is_empty()).map(|t| element(TAGS, &t));
    let mut tops: Vec<(u32, &[u8])> = vec![(INFO, &info), (TRACKS, &m.tracks)];
    if let Some(t) = &tags {
        tops.push((TAGS, t));
    }
    if let Some(a) = &m.attachments {
        tops.push((ATTACHMENTS, a));
    }
    let seek_len = |n: usize| 4 + 1 + 21 * n as u64;
    let seg_at = m.header.len() as u64 + 12;
    let mut pos = seek_len(tops.len() + 1);
    let mut places = vec![];
    for (id, b) in &tops {
        places.push((*id, pos));
        pos += b.len() as u64;
    }
    // where each cluster is, how long its data are, and its cue: (time, where the first picture's block is in it)
    let mut laid = vec![];
    for (ts, r) in &clusters {
        let stamp = unsigned(0xe7, *ts as u64).len() as u64;
        let mut inner = stamp;
        let mut cue = None;
        for o in &outs[r.clone()] {
            if o.picture && cue.is_none() {
                cue = Some((o.ts, inner));
            }
            inner += block_el(o);
        }
        laid.push((pos, inner, cue));
        pos += 4 + 8 + inner;
    }
    let cues: Vec<u8> = laid
        .iter()
        .filter_map(|(at, _, cue)| {
            let (t, rel) = (*cue)?;
            let positions = element(0xb7, &[unsigned(0xf7, l.number), unsigned(0xf1, *at), unsigned(0xf0, rel)].concat());
            Some(element(0xbb, &[unsigned(0xb3, t as u64), positions].concat()))
        })
        .flatten()
        .collect();
    let cues = element(CUES, &cues);
    places.push((CUES, pos));
    pos += cues.len() as u64;
    let seek: Vec<u8> = places
        .iter()
        .flat_map(|(id, at)| {
            element(0x4dbb, &[element(0x53ab, &id.to_be_bytes()), [&id_bytes(0x53ac)[..], &[0x88], &at.to_be_bytes()].concat()].concat())
        })
        .collect();
    debug_assert_eq!(seek.len() as u64 + 5, seek_len(places.len()));
    let out = Output::create(dst, Taken::Fail)?;
    let mut w = Seq { out: &out, at: 0, buf: Vec::with_capacity(4 << 20) };
    w.put(&m.header)?;
    w.put(&id_bytes(SEGMENT))?;
    w.put(&size8(pos))?;
    w.put(&element(SEEK_HEAD, &seek))?;
    for (_, b) in &tops {
        w.put(b)?;
    }
    let total: u64 = outs.iter().map(|o| o.len).sum::<u64>().max(1);
    let mut done = 0;
    let mut data = vec![];
    for ((ts, r), (at, inner, _)) in clusters.iter().zip(&laid) {
        debug_assert_eq!(w.pos(), seg_at + at);
        w.put(&id_bytes(CLUSTER))?;
        w.put(&size8(*inner))?;
        w.put(&unsigned(0xe7, *ts as u64))?;
        for o in &outs[r.clone()] {
            data.resize(o.len as usize, 0);
            m.file.read_exact_at(&mut data, o.src).with_context(|| format!("cannot read {}", src.display()))?;
            w.put(&[0xa3])?;
            w.put(&size(block_len(o)))?;
            w.put(&track_vint(o.track))?;
            w.put(&((o.ts - ts) as i16).to_be_bytes())?;
            w.put(&[o.flags])?;
            w.put(&data)?;
            done += o.len;
            step(done as f64 / total as f64)?;
        }
    }
    w.put(&cues)?;
    debug_assert_eq!(w.pos(), seg_at + pos);
    w.flush()?;
    out.commit()?;
    Ok(())
}
/// Tags without those that count what the whole file holds (its length, frames, bytes, rate of bits; the timecode of its beginning).
fn counted_out(d: &[u8]) -> Vec<u8> {
    const COUNTED: [&str; 8] = [
        "DURATION",
        "NUMBER_OF_FRAMES",
        "NUMBER_OF_BYTES",
        "BPS",
        "_STATISTICS_TAGS",
        "_STATISTICS_WRITING_APP",
        "_STATISTICS_WRITING_DATE_UTC",
        "TIMECODE",
    ];
    let mut out = vec![];
    for (id, body, whole) in kids(d) {
        match id {
            0x7373 => {
                let all = kids(body);
                let kept: Vec<u8> = all
                    .iter()
                    .filter(|k| k.0 != CRC && k.0 != VOID)
                    .filter(|k| {
                        k.0 != 0x67c8
                            || !kid(k.1, 0x45a3)
                                .is_some_and(|n| COUNTED.contains(&String::from_utf8_lossy(n).to_ascii_uppercase().as_str()))
                    })
                    .flat_map(|k| k.2.to_vec())
                    .collect();
                if all.iter().any(|k| k.0 == 0x67c8) && kids(&kept).iter().any(|k| k.0 == 0x67c8) {
                    out.extend(element(0x7373, &kept))
                }
            }
            CRC | VOID => {}
            _ => out.extend(whole),
        }
    }
    out
}
/// Writes one after the other, in pieces of some megabytes.
struct Seq<'a> {
    out: &'a Output,
    at: u64,
    buf: Vec<u8>,
}
impl Seq<'_> {
    fn put(&mut self, b: &[u8]) -> Result<()> {
        self.buf.extend_from_slice(b);
        if self.buf.len() >= 4 << 20 {
            self.flush()?;
        }
        Ok(())
    }
    fn pos(&self) -> u64 {
        self.at + self.buf.len() as u64
    }
    fn flush(&mut self) -> Result<()> {
        self.out.write_all_at(&self.buf, self.at).with_context(|| format!("cannot write {}", self.out.path().display()))?;
        self.at += self.buf.len() as u64;
        self.buf.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_of_ebml() {
        for n in [0u64, 1, 126, 127, 128, 16382, 16383, 1 << 40] {
            let b = size(n);
            assert_eq!(vint(&b, false), Some((n, b.len())), "{n}");
        }
        assert_eq!(size(127).len(), 2, "all ones is the unknown size");
        assert_eq!(vint(&size8(5), false), Some((5, 8)));
        assert_eq!(id_bytes(CLUSTER), [0x1f, 0x43, 0xb6, 0x75]);
        assert_eq!(id_bytes(0xa3), [0xa3]);
        assert_eq!(unsigned(0xe7, 0), [0xe7, 0x81, 0]);
        assert_eq!(unsigned(0xe7, 300), [0xe7, 0x82, 1, 44]);
        let d = [unsigned(0xd7, 1), element(0x86, b"V_FFV1")].concat();
        assert_eq!(kid(&d, 0x86), Some(&b"V_FFV1"[..]));
        let tag = |name: &str| element(0x67c8, &[element(0x45a3, name.as_bytes()), element(0x4487, b"x")].concat());
        let tags = [
            element(0x7373, &[element(0x63c0, &[]), tag("DURATION")].concat()),
            element(0x7373, &[element(0x63c0, &[]), tag("ENCODER"), tag("BPS")].concat()),
        ]
        .concat();
        let kept = counted_out(&tags);
        assert_eq!(kids(&kept).len(), 1);
        assert_eq!(kids(kids(&kept)[0].1).len(), 2, "its targets and what does not count the whole");
    }
    /// A part of a Matroska file, of known sizes and of unknown ones (as a live stream is written): the blocks of its frames and the samples of its sound,
    /// read back by Pounce and by ffmpeg; its seek head names where its elements are; it is written whole or not at all, and never over another file.
    #[test]
    fn a_part_is_written_whole_or_not_at_all() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/trim-mkv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = FrameRate::new(25, 1);
        let md5 = |p: &Path| {
            let o = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(p)
                .args(["-map", "0:v:0", "-f", "framemd5", "-"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.starts_with('#'))
                .map(|l| l.rsplit(',').next().unwrap_or("").trim().to_string())
                .collect::<Vec<_>>()
        };
        for live in ["0", "1"] {
            let src = dir.join(format!("src{live}.mkv"));
            let made = std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x240:rate=25,trim=end_frame=50",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=440:d=3:r=48000",
                ])
                .args(["-c:v", "ffv1", "-level", "3", "-g", "1", "-c:a", "pcm_s16le", "-shortest", "-threads", "2", "-live", live])
                .arg(&src)
                .status()
                .is_ok_and(|s| s.success());
            if !made {
                pn_base::skips::missing("ffmpeg");
                return;
            }
            let part = plan(&src, (r.from_frame(12), r.from_frame(28))).unwrap().unwrap();
            assert_eq!(part, (r.from_frame(12), r.from_frame(28)));
            let out = dir.join(format!("part{live}.mkv"));
            // stopped: nothing is left, neither under its name nor beside it
            let mut n = 0;
            assert!(
                write(&src, &out, part, &mut |_| {
                    n += 1;
                    if n > 3 { bail!("stopped") } else { Ok(()) }
                })
                .is_err()
            );
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "{live}");
            let mut last = 0.0;
            write(&src, &out, part, &mut |f| {
                last = f;
                Ok(())
            })
            .unwrap();
            assert!(last > 0.99);
            assert!(write(&src, &out, part, &mut |_| Ok(())).is_err(), "never over another file");
            // what Pounce reads of it
            let c = pn_demux::open(&out).unwrap();
            let v = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
            let a = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Audio).unwrap();
            assert_eq!(v.samples.len(), 16);
            assert_eq!(a.samples.iter().map(|s| s.dur as i64).sum::<i64>(), 16 * 1920);
            assert_eq!(a.start, Time::ZERO);
            assert!(md5(&out) == md5(&src)[12..28], "{live}");
            // its seek head names what is where
            let m = Mkv::open(&out).unwrap().unwrap();
            let seg = m.el_at(m.header.len() as u64).unwrap().unwrap();
            let head = m.el_at(seg.at).unwrap().unwrap();
            assert_eq!(head.id, SEEK_HEAD);
            let seeks = kids(&m.read(head.at, head.len).unwrap())
                .into_iter()
                .map(|k| (uint(kid(k.1, 0x53ab).unwrap()) as u32, uint(kid(k.1, 0x53ac).unwrap())))
                .collect::<Vec<_>>();
            assert!(seeks.len() >= 3 && seeks.iter().any(|s| s.0 == CUES));
            for (id, at) in seeks {
                assert_eq!(m.el_at(seg.at + at).unwrap().unwrap().id, id);
            }
            std::fs::remove_file(&out).unwrap();
            std::fs::remove_file(&src).unwrap();
        }
        std::fs::remove_dir(&dir).unwrap();
    }

    /// Damaged files: refused or cut, never a panic, never an endless loop. Bytes of its headers, its index and anywhere are changed.
    #[test]
    fn damage_is_refused_or_cut() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/trim-mkv-damage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x120:rate=25,trim=end_frame=50",
                "-f",
                "lavfi",
                "-i",
                "sine=440:d=3:r=48000",
            ])
            .args(["-c:v", "ffv1", "-level", "3", "-g", "1", "-c:a", "pcm_s16le", "-shortest", "-threads", "2"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        if !made {
            pn_base::skips::missing("ffmpeg");
            return;
        }
        let good = std::fs::read(&src).unwrap();
        let (bad, out) = (dir.join("bad.mkv"), dir.join("out.mkv"));
        let r = FrameRate::new(25, 1);
        let t = std::time::Instant::now();
        let mut x = 7u64;
        let (mut cut, mut whole) = (0, 0);
        for i in 0..300 {
            let mut b = good.clone();
            for _ in 0..3 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let n = b.len();
                let at = match i % 3 {
                    0 => (x >> 20) as usize % 4096.min(n),
                    1 => n - 1 - (x >> 20) as usize % 4096.min(n),
                    _ => (x >> 20) as usize % n,
                };
                b[at] = (x >> 50) as u8;
            }
            std::fs::write(&bad, &b).unwrap();
            match plan(&bad, (r.from_frame(10), r.from_frame(20))) {
                Ok(Ok(p)) => {
                    cut += 1;
                    let _ = write(&bad, &out, p, &mut |_| Ok(()));
                    let _ = std::fs::remove_file(&out);
                }
                _ => whole += 1,
            }
        }
        assert!(t.elapsed() < std::time::Duration::from_secs(60), "{:?}", t.elapsed());
        println!("{cut} cut, {whole} copied whole");
        for f in [&src, &bad] {
            std::fs::remove_file(f).unwrap();
        }
        std::fs::remove_dir(&dir).unwrap();
    }
}
