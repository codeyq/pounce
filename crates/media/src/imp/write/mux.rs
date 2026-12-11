//! MOV/MP4 writer. Safe code.
//!
//! Why not AVAssetWriter: it paces its inputs against each other, so one thread appending audio and video unevenly can deadlock; it
//! defaults to inexact timescales; it cannot write timecode tracks into MP4; and it reports misuse through Objective-C exceptions.
//!
//! The file grows under a temporary name and is renamed when complete. Small files are assembled in memory so that they need no padding;
//! larger ones reserve room for the movie header in front of the media data and are shifted in place when that was not enough.
use pn_base::*;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Brand {
    Mov,
    Mp4,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Media {
    Video { w: u32, h: u32 },
    Audio,
    Timecode,
    /// Subtitles in a language (packed ISO 639-2), as WebVTT (ISO/IEC 14496-30) or as timed text.
    Subtitles { language: u16, vtt: bool },
    /// Chapter titles.
    Chapters,
    /// Closed captions (CEA-608).
    Captions,
    /// What is said of moments (QuickTime File Format, timed metadata).
    Moments,
}
#[derive(Copy, Clone, Debug)]
struct Sample {
    size: u32,
    /// Presentation time in track units.
    pts: i64,
    sync: bool,
}
struct Chunk {
    offset: u64,
    /// First sample index.
    first: u32,
    count: u32,
    end: u64,
    /// Which sample entry they are of, from 0.
    of: u32,
}
pub struct Track {
    pub media: Media,
    pub timescale: u32,
    /// Complete sample entry box.
    pub entry: Vec<u8>,
    /// Further ones, and which of all samples are of that come now.
    more: Vec<Vec<u8>>,
    of: u32,
    /// Duration of the last sample (and of every sample of constant-rate tracks).
    pub unit: u32,
    /// Presented range in track units: (media time of the first presented unit, length). None: everything.
    pub edit: Option<(i64, i64)>,
    /// Constant-size constant-duration samples (PCM): bytes per sample.
    pub fixed: Option<u32>,
    /// Samples are only decodable after one earlier sample (AAC).
    pub roll: bool,
    /// Extended language tag box.
    pub tag: Vec<u8>,
    pub name: String,
    /// ISO 639-2.
    pub language: String,
    /// Width and height of a pixel.
    pub par: (u32, u32),
    /// Further boxes of the track.
    pub around: Vec<u8>,
    /// QuickTime graphics mode of pictures.
    pub graphics: u16,
    /// Another audio stream than the first: not played unless it is chosen.
    pub alternate: bool,
    samples: Vec<Sample>,
    /// PCM: number of fixed samples.
    fixed_count: u64,
    chunks: Vec<Chunk>,
}
impl Track {
    /// The last picture, or the sound of the last piece that lies beyond a place of the file, is none of the movie.
    fn take_back(&mut self, beyond: u64) {
        let Some(c) = self.chunks.last_mut() else { return };
        let (n, bytes) = match self.fixed {
            Some(size) => {
                let n = c.end.saturating_sub(beyond).div_ceil(size as u64).clamp(1, c.count as u64);
                self.fixed_count -= n;
                (n as u32, n * size as u64)
            }
            None => (1, self.samples.pop().map_or(0, |s| s.size as u64)),
        };
        (c.count, c.end) = (c.count - n, c.end - bytes);
        if c.count == 0 {
            self.chunks.pop();
        }
    }
    pub fn new(media: Media, timescale: u32, unit: u32) -> Track {
        Track {
            media,
            timescale,
            entry: vec![],
            around: vec![],
            more: vec![],
            of: 0,
            unit,
            edit: None,
            fixed: None,
            roll: false,
            tag: vec![],
            name: String::new(),
            language: String::new(),
            par: (1, 1),
            graphics: 0x40,
            alternate: false,
            samples: vec![],
            fixed_count: 0,
            chunks: vec![],
        }
    }
    fn len(&self) -> u64 {
        if self.fixed.is_some() { self.fixed_count } else { self.samples.len() as u64 }
    }
}

// ------------------------------------------------------------------ boxes
pub fn bx(t: &[u8; 4], body: impl AsRef<[u8]>) -> Vec<u8> {
    let b = body.as_ref();
    let mut o = Vec::with_capacity(b.len() + 8);
    o.extend((b.len() as u32 + 8).to_be_bytes());
    o.extend(t);
    o.extend(b);
    o
}
pub fn full(t: &[u8; 4], version: u8, flags: u32, body: impl AsRef<[u8]>) -> Vec<u8> {
    let mut b = vec![version];
    b.extend(&flags.to_be_bytes()[1..]);
    b.extend(body.as_ref());
    bx(t, b)
}
/// Big-endian byte builder.
#[derive(Default)]
pub struct Out(pub Vec<u8>);
impl Out {
    pub fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    pub fn u16(mut self, v: u16) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    pub fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    pub fn u64(mut self, v: u64) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    pub fn raw(mut self, b: impl AsRef<[u8]>) -> Self {
        self.0.extend(b.as_ref());
        self
    }
    pub fn zeros(mut self, n: usize) -> Self {
        self.0.resize(self.0.len() + n, 0);
        self
    }
}
const MATRIX: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];
fn matrix(o: Out) -> Out {
    MATRIX.iter().fold(o, |o, v| o.u32(*v))
}

// ------------------------------------------------------------------ sample tables
fn stts(deltas: impl Iterator<Item = u32>) -> Vec<u8> {
    let mut runs: Vec<(u32, u32)> = vec![];
    for d in deltas {
        match runs.last_mut() {
            Some(r) if r.1 == d => r.0 += 1,
            _ => runs.push((1, d)),
        }
    }
    let o = runs.iter().fold(Out::default().u32(runs.len() as u32), |o, r| o.u32(r.0).u32(r.1));
    full(b"stts", 0, 0, o.0)
}
/// Decode times for samples in decode order with the given presentation times: the sorted presentation times, shifted so that no sample
/// is presented before it is decoded. Returns (dts per sample, shift).
pub fn decode_times(pts: &[i64]) -> (Vec<i64>, i64) {
    let mut s = pts.to_vec();
    s.sort_unstable();
    let shift = s.iter().zip(pts).map(|(d, p)| d - p).max().unwrap_or(0).max(0);
    (s, shift)
}
struct Tables {
    stbl: Vec<u8>,
    /// Media duration and the media time at which presentation starts, in track units.
    duration: i64,
    start: i64,
    /// How late the first sample is presented, in track units.
    lead: i64,
}
fn tables(t: &Track, delta: u64) -> Tables {
    let mut body = full(b"stsd", 0, 0, Out::default().u32(1 + t.more.len() as u32).raw(&t.entry).raw(t.more.concat()).0);
    let (duration, mut start, lead) = match t.fixed {
        Some(size) => {
            let n = t.fixed_count;
            body.extend(stts_const(n as u32, t.unit));
            body.extend(stsc(t));
            body.extend(full(b"stsz", 0, 0, Out::default().u32(size).u32(n as u32).0));
            (n as i64 * t.unit as i64, 0, 0)
        }
        None => {
            let pts: Vec<i64> = t.samples.iter().map(|s| s.pts).collect();
            let (dts, shift) = decode_times(&pts);
            let first = dts.first().copied().unwrap_or(0);
            let n = dts.len();
            body.extend(stts((0..n).map(|i| if i + 1 < n { (dts[i + 1] - dts[i]) as u32 } else { t.unit })));
            // composition offsets only when frames are reordered
            if pts.iter().zip(&dts).any(|(p, d)| p + shift != *d) {
                let mut runs: Vec<(u32, u32)> = vec![];
                for (p, d) in pts.iter().zip(&dts) {
                    let c = (p + shift - d) as u32;
                    match runs.last_mut() {
                        Some(r) if r.1 == c => r.0 += 1,
                        _ => runs.push((1, c)),
                    }
                }
                body.extend(full(b"ctts", 0, 0, runs.iter().fold(Out::default().u32(runs.len() as u32), |o, r| o.u32(r.0).u32(r.1)).0));
            }
            if matches!(t.media, Media::Video { .. }) && t.samples.iter().any(|s| !s.sync) {
                let k: Vec<u32> = t.samples.iter().enumerate().filter(|s| s.1.sync).map(|s| s.0 as u32 + 1).collect();
                body.extend(full(b"stss", 0, 0, k.iter().fold(Out::default().u32(k.len() as u32), |o, v| o.u32(*v)).0));
            }
            if t.roll {
                body.extend(full(b"sgpd", 1, 0, Out::default().raw(b"roll").u32(2).u32(1).u16(0xffff).0));
                body.extend(full(b"sbgp", 0, 0, Out::default().raw(b"roll").u32(1).u32(n as u32).u32(1).0));
            }
            body.extend(stsc(t));
            let o = t.samples.iter().fold(Out::default().u32(0).u32(n as u32), |o, s| o.u32(s.size));
            body.extend(full(b"stsz", 0, 0, o.0));
            let end = dts.last().map_or(0, |d| d - first + t.unit as i64);
            // presentation of the earliest frame, measured from the first decode time
            (end, shift, first.max(0))
        }
    };
    if let Some((s, _)) = t.edit {
        start += s
    }
    let far = t.chunks.iter().map(|c| c.offset + delta).max().unwrap_or(0) > u32::MAX as u64;
    let o = Out::default().u32(t.chunks.len() as u32);
    body.extend(if far {
        full(b"co64", 0, 0, t.chunks.iter().fold(o, |o, c| o.u64(c.offset + delta)).0)
    } else {
        full(b"stco", 0, 0, t.chunks.iter().fold(o, |o, c| o.u32((c.offset + delta) as u32)).0)
    });
    Tables { stbl: bx(b"stbl", body), duration, start, lead }
}
fn stts_const(n: u32, d: u32) -> Vec<u8> {
    full(b"stts", 0, 0, Out::default().u32(1).u32(n).u32(d).0)
}
fn stsc(t: &Track) -> Vec<u8> {
    let mut runs: Vec<(u32, u32, u32)> = vec![];
    for (i, c) in t.chunks.iter().enumerate() {
        if runs.last().is_none_or(|r| (r.1, r.2) != (c.count, c.of + 1)) {
            runs.push((i as u32 + 1, c.count, c.of + 1))
        }
    }
    full(b"stsc", 0, 0, runs.iter().fold(Out::default().u32(runs.len() as u32), |o, r| o.u32(r.0).u32(r.1).u32(r.2)).0)
}

// ------------------------------------------------------------------ movie header
/// Units of the movie clock per second: exact for every track when that fits.
fn movie_timescale(tracks: &[Track]) -> u32 {
    fn gcd(a: u64, b: u64) -> u64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let mut l = 1u64;
    for t in tracks {
        let n = t.timescale.max(1) as u64;
        let next = l / gcd(l, n) * n;
        if next > i32::MAX as u64 {
            break;
        }
        l = next
    }
    l.max(600) as u32
}
/// Packed ISO 639-2 code; "und" when it is none.
fn language(l: &str) -> u16 {
    let b = l.as_bytes();
    if b.len() == 3 && b.iter().all(u8::is_ascii_lowercase) { b.iter().fold(0, |v, c| v << 5 | (c - 0x60) as u16) } else { 0x55c4 }
}
fn hdlr(brand: Brand, sub: &[u8; 4], name: &str) -> Vec<u8> {
    match brand {
        Brand::Mov => {
            let n = name.len().min(255);
            full(b"hdlr", 0, 0, Out::default().raw(b"mhlr").raw(sub).raw(b"appl").zeros(8).u8(n as u8).raw(&name.as_bytes()[..n]).0)
        }
        Brand::Mp4 => full(b"hdlr", 0, 0, Out::default().u32(0).raw(sub).zeros(12).raw(name).u8(0).0),
    }
}
/// Creation and modification time, something in between, and a duration: 32-bit fields unless the duration needs 64 bits.
fn times(created: u32, largest: u64, mid: impl Fn(Out, bool) -> Out, duration: u64) -> (u8, Out) {
    let wide = largest > u32::MAX as u64;
    let o = Out::default();
    if wide {
        (1, mid(o.u64(created as u64).u64(created as u64), wide).u64(duration))
    } else {
        (0, mid(o.u32(created).u32(created), wide).u32(duration as u32))
    }
}
/// `link`: timecode and chapter tracks.
/// The width of pictures on the screen, 16.16.
fn seen(t: &Track, w: u32) -> u32 {
    let (a, b) = (t.par.0.max(1) as u64, t.par.1.max(1) as u64);
    (((w as u64) << 16) * a / b).min(u32::MAX as u64) as u32
}
fn trak(t: &Track, id: u32, brand: Brand, movie: u32, link: (Option<u32>, Option<u32>), created: u32, delta: u64) -> (Vec<u8>, u64) {
    let tb = tables(t, delta);
    let ts = t.timescale as i64;
    let len = t.edit.map_or(tb.duration, |e| e.1);
    let presented = mul_div(len, movie as i64, ts).max(0) as u64;
    let (volume, w, h) = match t.media {
        Media::Audio => (0x100, 0, 0),
        // as wide as it is seen
        Media::Video { w, h } => (0, seen(t, w), h << 16),
        Media::Timecode | Media::Subtitles { .. } | Media::Chapters | Media::Captions | Media::Moments => (0, 0, 0),
    };
    // of sounds and of subtitles players offer one
    let group = match t.media {
        Media::Audio => 1,
        Media::Subtitles { .. } | Media::Captions => 2,
        _ => 0,
    };
    let flags = match (t.media, brand) {
        // in the movie, but neither shown nor played
        (Media::Chapters, _) => 2,
        (_, _) if t.alternate => 2,
        (_, Brand::Mov) => 15,
        _ => 3,
    };
    let lead = mul_div(tb.lead, movie as i64, ts).max(0) as u64;
    let presented = presented + lead;
    let (v, o) = times(created, lead + presented, |o, _| o.u32(id).u32(0), presented);
    let mut body = full(b"tkhd", v, flags, matrix(o.zeros(8).u16(0).u16(group).u16(volume).u16(0)).u32(w).u32(h).0);
    if brand == Brand::Mov {
        if let Media::Video { w, h } = t.media {
            let dim = |n: &[u8; 4], w: u32| full(n, 0, 0, Out::default().u32(w).u32(h << 16).0);
            body.extend(bx(b"tapt", [dim(b"clef", seen(t, w)), dim(b"prof", seen(t, w)), dim(b"enof", w << 16)].concat()))
        }
    }
    // a track that starts late begins with an empty edit
    let edits: Vec<(u64, i64)> = if lead > 0 { vec![(lead, -1), (presented - lead, tb.start)] } else { vec![(presented, tb.start)] };
    let wide = edits.iter().any(|e| e.0 > u32::MAX as u64 || e.1 > i32::MAX as i64);
    let list = edits.iter().fold(Out::default().u32(edits.len() as u32), |o, e| {
        if wide { o.u64(e.0).u64(e.1 as u64) } else { o.u32(e.0 as u32).u32(e.1 as i32 as u32) }.u32(0x10000)
    });
    body.extend(bx(b"edts", full(b"elst", wide as u8, 0, list.0)));
    let refs: Vec<u8> = [(b"tmcd", link.0), (b"chap", link.1)].into_iter().flat_map(|(k, id)| id.map(|id: u32| bx(k, id.to_be_bytes())).unwrap_or_default()).collect();
    if !refs.is_empty() {
        body.extend(bx(b"tref", refs))
    }
    let (sub, name): (&[u8; 4], &str) = match t.media {
        Media::Video { .. } => (b"vide", "Core Media Video"),
        Media::Audio => (b"soun", "Core Media Audio"),
        Media::Timecode => (b"tmcd", "Core Media Time Code"),
        Media::Subtitles { vtt: true, .. } => (b"text", "WebVTT"),
        Media::Subtitles { .. } => (b"sbtl", "Core Media Subtitle"),
        Media::Chapters => (b"text", "Core Media Text"),
        Media::Captions => (b"clcp", "Core Media Closed Caption"),
        Media::Moments => (b"meta", "Core Media Metadata"),
    };
    let name = if t.name.is_empty() { name } else { &t.name };
    let language = if let Media::Subtitles { language, .. } = t.media { language } else { language(&t.language) };
    let (v, o) = times(created, tb.duration.max(0) as u64, |o, _| o.u32(t.timescale), tb.duration.max(0) as u64);
    let mut mdhd = full(b"mdhd", v, 0, o.u16(language).u16(0).0);
    mdhd.extend(&t.tag);
    let head = match t.media {
        Media::Video { .. } if brand == Brand::Mov => full(b"vmhd", 0, 1, Out::default().u16(t.graphics).u16(0x8000).u16(0x8000).u16(0x8000).0),
        Media::Video { .. } => full(b"vmhd", 0, 1, [0; 8]),
        Media::Audio => full(b"smhd", 0, 0, [0; 4]),
        Media::Subtitles { .. } => full(b"nmhd", 0, 0, []),
        Media::Captions | Media::Moments => bx(b"gmhd", full(b"gmin", 0, 0, Out::default().u16(0x40).u16(0x8000).u16(0x8000).u16(0x8000).u32(0).0)),
        Media::Chapters => {
            let gmin = full(b"gmin", 0, 0, Out::default().u16(0x40).u16(0x8000).u16(0x8000).u16(0x8000).u32(0).0);
            bx(b"gmhd", [gmin, bx(b"text", matrix(Out::default()).0)].concat())
        }
        Media::Timecode => {
            let gmin = full(b"gmin", 0, 0, Out::default().u16(0x40).u16(0x8000).u16(0x8000).u16(0x8000).u32(0).0);
            let tcmi = full(
                b"tcmi",
                0,
                0,
                Out::default()
                    .u16(22)
                    .u16(0)
                    .u16(12)
                    .u16(0)
                    .u16(0)
                    .u16(0)
                    .u16(0)
                    .u16(0xffff)
                    .u16(0xffff)
                    .u16(0xffff)
                    .u8(7)
                    .raw("Courier")
                    .0,
            );
            bx(b"gmhd", [gmin, bx(b"tmcd", tcmi)].concat())
        }
    };
    let dref = match brand {
        Brand::Mov => full(b"dref", 0, 0, Out::default().u32(1).raw(full(b"alis", 0, 1, [])).0),
        Brand::Mp4 => full(b"dref", 0, 0, Out::default().u32(1).raw(full(b"url ", 0, 1, [])).0),
    };
    let mut minf = head;
    if brand == Brand::Mov {
        let n = "Core Media Data Handler";
        minf.extend(full(b"hdlr", 0, 0, Out::default().raw(b"dhlralisappl").zeros(8).u8(n.len() as u8).raw(n).0))
    }
    minf.extend(bx(b"dinf", dref));
    minf.extend(tb.stbl);
    body.extend(bx(b"mdia", [mdhd, hdlr(brand, sub, name), bx(b"minf", minf)].concat()));
    if !t.name.is_empty() {
        // what players list the track as
        body.extend(bx(b"udta", bx(b"name", t.name.as_bytes())))
    }
    body.extend_from_slice(&t.around);
    (bx(b"trak", body), presented)
}

// ------------------------------------------------------------------ file
const MEMORY: usize = 32 << 20;
/// Longest stretch of one track between switches, in bytes.
const MAX_CHUNK: u64 = 8 << 20;
pub struct Muxer {
    path: PathBuf,
    f: pn_base::Output,
    brand: Brand,
    faststart: bool,
    /// Beginning of the file while it still fits in memory.
    mem: Option<Vec<u8>>,
    /// Room for the movie header in front of the media data once the file went to disk.
    reserve: u64,
    /// Offset just past the last media byte (file offsets; the media data starts after `head`).
    pos: u64,
    head: u64,
    pub tracks: Vec<Track>,
    pub metadata: Vec<(String, String)>,
    /// Beginning and title.
    pub chapters: Vec<(Time, String)>,
    /// JPEG or PNG file.
    pub cover: Vec<u8>,
    /// Seconds since 1904, 0 = not stated.
    pub created: u32,
    /// A sound file (.m4a).
    pub audio_only: bool,
    open: Option<usize>,
    /// File offsets of content light levels that were written before the pictures were known.
    light: Vec<u64>,
    /// Content credentials stand behind the header (C2PA, A.5.2): they are made when everything else is written.
    pub credentials: Option<pn_demux::credentials::Maker>,
}
fn ftyp(b: Brand) -> Vec<u8> {
    match b {
        Brand::Mov => bx(b"ftyp", Out::default().raw(b"qt  ").u32(0).raw(b"qt  ").0),
        Brand::Mp4 => bx(b"ftyp", Out::default().raw(b"mp42").u32(1).raw(b"isommp41mp42").0),
    }
}
/// Space for a 64-bit `mdat` header.
const MDAT: u64 = 16;
impl Muxer {
    pub fn create(path: &Path, brand: Brand, faststart: bool, reserve: u64, taken: Taken) -> Result<Muxer> {
        let f = pn_base::Output::create(path, taken)?;
        let head = ftyp(brand).len() as u64 + MDAT;
        Ok(Muxer {
            path: path.into(),
            f,
            brand,
            faststart,
            mem: Some(vec![]),
            reserve: if faststart { reserve } else { 0 },
            pos: head,
            head,
            tracks: vec![],
            metadata: vec![],
            chapters: vec![],
            cover: vec![],
            created: 0,
            audio_only: false,
            open: None,
            light: vec![],
            credentials: None,
        })
    }
    /// The name it was asked for.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// It goes onto the disk from its beginning on.
    pub fn at_once(&mut self) -> Result<()> {
        self.spill()
    }
    /// Something went wrong, and what was written is to be a movie all the same (`at_once`): its list has what is there. `tracks`: how many there were before anything was
    /// written behind them. `room`: the disk takes no more, and what came last makes room for that list.
    pub fn keep(&mut self, tracks: usize, room: bool) -> Result<()> {
        let there = self.pos;
        self.tracks.truncate(tracks);
        let to = there.saturating_sub(if room { self.moov(0).len() as u64 + 4096 } else { 0 });
        let head = self.head;
        let end = |t: &Track| t.chunks.last().map_or(head, |c| c.end);
        for t in &mut self.tracks {
            while end(t) > to && (end(t) > there || t.len() > 1) {
                t.take_back(to)
            }
        }
        // (pictures come in the order in which they are decoded: of the last ones some may not be there)
        let t = &mut self.tracks[0];
        while t.samples.len() > 1 && t.samples.iter().rev().take(32).any(|s| s.pts >= t.samples.len() as i64 * t.unit as i64) {
            t.take_back(0)
        }
        (self.pos, self.open) = (self.tracks.iter().map(end).max().unwrap_or(head), None);
        Ok(self.f.set_len(self.pos)?)
    }
    fn write(&mut self, d: &[u8]) -> Result<()> {
        if let Some(m) = &mut self.mem {
            m.extend_from_slice(d);
            self.pos += d.len() as u64;
            if m.len() > MEMORY {
                self.spill()?
            }
            return Ok(());
        }
        self.f.write_all_at(d, self.pos).with_context(|| format!("cannot write {} (disk full?)", self.path.display()))?;
        self.pos += d.len() as u64;
        Ok(())
    }
    /// Move from memory to disk, leaving the reserved room in front.
    fn spill(&mut self) -> Result<()> {
        let Some(m) = self.mem.take() else { return Ok(()) };
        self.head += self.reserve;
        self.pos += self.reserve;
        for t in &mut self.tracks {
            for c in &mut t.chunks {
                c.offset += self.reserve;
                c.end += self.reserve
            }
        }
        self.light.iter_mut().for_each(|x| *x += self.reserve);
        self.f.write_all_at(&m, self.head).with_context(|| format!("cannot write {} (disk full?)", self.path.display()))
    }
    fn chunk(&mut self, track: usize, size: u64) -> &mut Chunk {
        let pos = self.pos;
        let first = self.tracks[track].len() as u32;
        let of = self.tracks[track].of;
        let fresh =
            self.open != Some(track) || self.tracks[track].chunks.last().is_none_or(|c| c.end != pos || pos + size - c.offset > MAX_CHUNK || c.of != of);
        self.open = Some(track);
        let t = &mut self.tracks[track];
        if fresh {
            t.chunks.push(Chunk { offset: pos, first, count: 0, end: pos, of })
        }
        t.chunks.last_mut().unwrap()
    }
    /// One access unit, in decode order.
    pub fn sample(&mut self, track: usize, data: &[u8], pts: i64, sync: bool) -> Result<()> {
        ensure!(data.len() <= u32::MAX as usize, "sample too large");
        let n = data.len() as u64;
        let c = self.chunk(track, n);
        c.count += 1;
        c.end += n;
        let _ = c.first;
        self.tracks[track].samples.push(Sample { size: data.len() as u32, pts, sync });
        self.write(data)
    }
    /// The samples of a track that follow are of this configuration.
    pub fn describe(&mut self, track: usize, entry: Vec<u8>) {
        let t = &mut self.tracks[track];
        if t.entry.is_empty() {
            t.entry = entry;
            return;
        }
        let known = std::iter::once(&t.entry).chain(&t.more).position(|e| *e == entry);
        t.of = known.unwrap_or_else(|| {
            t.more.push(entry);
            t.more.len()
        }) as u32;
    }
    /// The next sample has a content light level at these places.
    pub fn light_in_next(&mut self, places: &[usize]) {
        self.light.extend(places.iter().map(|x| self.pos + *x as u64))
    }
    /// Corrects the content light levels written so far, in the samples and in the sample entry.
    pub fn set_light(&mut self, v: [u8; 4]) -> Result<()> {
        for at in &self.light {
            match &mut self.mem {
                Some(m) => {
                    let i = (*at - self.head) as usize;
                    m.get_mut(i..i + 4).context("light level outside the media data")?.copy_from_slice(&v)
                }
                None => self.f.write_all_at(&v, *at)?,
            }
        }
        for e in self.tracks.iter_mut().flat_map(|t| std::iter::once(&mut t.entry).chain(&mut t.more)) {
            let mut i = 0;
            while let Some(p) = e[i..].windows(4).position(|x| x == b"clli") {
                i += p + 4;
                if let Some(x) = e.get_mut(i..i + 4) {
                    x.copy_from_slice(&v)
                }
            }
        }
        Ok(())
    }
    /// PCM frames.
    pub fn frames(&mut self, track: usize, data: &[u8]) -> Result<()> {
        let size = self.tracks[track].fixed.context("not a PCM track")? as u64;
        let n = data.len() as u64 / size;
        let c = self.chunk(track, n * size);
        c.count += n as u32;
        c.end += n * size;
        self.tracks[track].fixed_count += n;
        self.write(&data[..(n * size) as usize])
    }
    /// Samples written to a track and its last presentation time.
    pub fn progress(&self, track: usize) -> (u64, i64) {
        let t = &self.tracks[track];
        (t.len(), t.samples.iter().rev().take(16).map(|s| s.pts).max().unwrap_or(t.fixed_count as i64))
    }
    fn moov(&self, delta: u64) -> Vec<u8> {
        let live: Vec<usize> = (0..self.tracks.len()).filter(|i| self.tracks[*i].len() > 0).collect();
        let scale = movie_timescale(&self.tracks);
        let of = |m: Media| live.iter().position(|i| self.tracks[*i].media == m).map(|p| p as u32 + 1);
        let link = (of(Media::Timecode), of(Media::Chapters));
        // the pictures say where timecode and chapters are, without them the sound does
        let lead = live.iter().position(|i| matches!(self.tracks[*i].media, Media::Video { .. })).unwrap_or(0);
        let (mut body, mut duration) = (vec![], 0);
        for (k, i) in live.iter().enumerate() {
            let link = if k == lead { link } else { (None, None) };
            let (b, d) = trak(&self.tracks[*i], k as u32 + 1, self.brand, scale, link, self.created, delta);
            body.extend(b);
            if !matches!(self.tracks[*i].media, Media::Timecode | Media::Chapters) {
                duration = duration.max(d)
            }
        }
        let (v, o) = times(self.created, duration, |o, _| o.u32(scale), duration);
        let mut all = full(b"mvhd", v, 0, matrix(o.u32(0x10000).u16(0x100).zeros(10)).zeros(24).u32(live.len() as u32 + 1).0);
        all.extend(body);
        all.extend(super::tags::metadata(self.brand, &self.metadata, &self.cover, &self.chapters));
        bx(b"moov", all)
    }
    /// The chapters as a track of titles; `end`: where the picture ends, in units of its track.
    pub fn write_chapters(&mut self, end: i64) -> Result<()> {
        let scale = self.tracks[0].timescale;
        let at = |t: Time| t.max(Time::ZERO).to_scale(scale as i64).min(end - 1);
        let mut list: Vec<(i64, String)> = self.chapters.iter().map(|c| (at(c.0), c.1.clone())).collect();
        list.sort_by_key(|c| c.0);
        // one at a time: of those that begin together the last
        list.dedup_by(|b, a| a.0 == b.0 && { a.1 = std::mem::take(&mut b.1); true });
        if list.is_empty() {
            return Ok(());
        }
        // chapters fill the movie
        if list[0].0 > 0 {
            list.insert(0, (0, String::new()))
        }
        let last = list.last().map_or(0, |l| l.0);
        let mut t = Track::new(Media::Chapters, scale, (end - last).clamp(1, u32::MAX as i64) as u32);
        t.entry = super::tags::text_entry();
        self.tracks.push(t);
        let k = self.tracks.len() - 1;
        for (at, title) in &list {
            self.sample(k, &super::tags::text_sample(title), *at, true)?
        }
        Ok(())
    }
    /// The movie header, and behind it the room for what is said of the whole file.
    fn header(&self, delta: u64, room: &[u8]) -> Vec<u8> {
        [&self.moov(delta), room].concat()
    }
    /// The same, with chunk offsets that account for its own size in front of the media data.
    fn header_before(&self, room: &[u8]) -> Vec<u8> {
        let mut delta = self.header(0, room).len() as u64;
        for _ in 0..4 {
            let m = self.header(delta, room);
            if m.len() as u64 == delta {
                return m;
            }
            delta = m.len() as u64
        }
        self.header(delta, room)
    }
    fn mdat_header(&self) -> [u8; MDAT as usize] {
        let n = self.pos - self.head;
        let mut h = [0u8; MDAT as usize];
        if n + 8 > u32::MAX as u64 {
            h[..4].copy_from_slice(&1u32.to_be_bytes());
            h[4..8].copy_from_slice(b"mdat");
            h[8..].copy_from_slice(&(n + MDAT).to_be_bytes())
        } else {
            h[..4].copy_from_slice(&8u32.to_be_bytes());
            h[4..8].copy_from_slice(if self.brand == Brand::Mov { b"wide" } else { b"free" });
            h[8..12].copy_from_slice(&(n as u32 + 8).to_be_bytes());
            h[12..].copy_from_slice(b"mdat")
        }
        h
    }
    /// Writes the header, flushes to disk and gives the file its final name. Returns its size and the name.
    pub fn finish(mut self) -> Result<(u64, PathBuf)> {
        let size = self.close()?;
        self.named(size)
    }
    /// The header alone.
    pub fn close(&mut self) -> Result<u64> {
        self.finish_inner().with_context(|| format!("finishing {}", self.path.display()))
    }
    pub fn named(self, size: u64) -> Result<(u64, PathBuf)> {
        Ok((size, self.f.commit()?))
    }
    fn finish_inner(&mut self) -> Result<u64> {
        ensure!(self.tracks.iter().any(|t| t.len() > 0), "nothing was written");
        let mut ft = ftyp(self.brand);
        if self.audio_only {
            // as long as the other one
            ft = bx(b"ftyp", Out::default().raw(b"M4A ").u32(0).raw(b"M4A mp42isom").0);
        }
        let credentials = self.credentials.take();
        let room = credentials.as_ref().map(|c| c.boxed(&[0; 32])).transpose()?.unwrap_or_default();
        let end = match self.mem.take() {
            Some(m) if self.faststart => {
                let all = [ft, self.header_before(&room), self.mdat_header().to_vec(), m].concat();
                self.f.write_all_at(&all, 0)?;
                all.len() as u64
            }
            Some(m) => {
                let all = [ft, self.mdat_header().to_vec(), m, self.header(0, &room)].concat();
                self.f.write_all_at(&all, 0)?;
                all.len() as u64
            }
            None => {
                self.f.write_all_at(&ft, 0)?;
                if !self.faststart {
                    let header = self.header(0, &room);
                    self.f.write_all_at(&self.mdat_header(), self.head - MDAT)?;
                    self.f.write_all_at(&header, self.pos)?;
                    self.pos + header.len() as u64
                } else {
                    self.header_in_front(&ft, &room)?
                }
            }
        };
        self.f.set_len(end)?;
        if let Some(c) = credentials {
            c.seal(&|b, at| self.f.read_exact_at(b, at), &|b, at| self.f.write_all_at(b, at), end).context("the content credentials could not be written")?
        }
        Ok(end)
    }
    /// Header in the reserved room; when that is too small the media data moves towards the end of the file first.
    fn header_in_front(&mut self, ft: &[u8], behind: &[u8]) -> Result<u64> {
        let fits = |m: &[u8], room: u64| m.len() as u64 == room || m.len() as u64 + 8 <= room;
        let mut by = 0;
        let mut moov = self.header(0, behind);
        while !fits(&moov, self.reserve + by) {
            by = moov.len() as u64 + 8 - self.reserve;
            moov = self.header(by, behind)
        }
        if by > 0 {
            let mut buf = vec![0u8; 16 << 20];
            let mut at = self.pos;
            while at > self.head {
                let n = (at - self.head).min(buf.len() as u64);
                at -= n;
                self.f.read_exact_at(&mut buf[..n as usize], at)?;
                self.f.write_all_at(&buf[..n as usize], at + by)?;
            }
        }
        self.f.write_all_at(&moov, ft.len() as u64)?;
        let rest = self.reserve + by - moov.len() as u64;
        if rest > 0 {
            self.f.write_all_at(&Out::default().u32(rest as u32).raw(b"free").0, (ft.len() + moov.len()) as u64)?;
        }
        self.f.write_all_at(&self.mdat_header(), self.head - MDAT + by)?;
        Ok(self.pos + by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reordered_frames() {
        // I0 P4 B2 b1 b3 in decode order
        let (d, s) = decode_times(&[0, 4, 2, 1, 3]);
        assert_eq!((d.as_slice(), s), (&[0, 1, 2, 3, 4][..], 2));
        assert!([0, 4, 2, 1, 3].iter().zip(&d).all(|(p, d)| p + s >= *d));
        let (d, s) = decode_times(&[0, 10, 20]);
        assert_eq!((d.as_slice(), s), (&[0, 10, 20][..], 0));
        // gaps keep their place
        let (d, s) = decode_times(&[0, 30, 10]);
        assert_eq!((d.as_slice(), s), (&[0, 10, 30][..], 20));
    }
    #[test]
    fn timescales() {
        let t = |s| Track::new(Media::Audio, s, 1);
        assert_eq!(movie_timescale(&[t(24000), t(48000)]), 48000);
        assert_eq!(movie_timescale(&[t(30000), t(48000)]), 240000);
        assert_eq!(movie_timescale(&[t(60000), t(44100)]), 8_820_000);
        assert_eq!(movie_timescale(&[t(25)]), 600);
    }
    fn sizes(d: &[u8]) -> Vec<([u8; 4], u64)> {
        let (mut p, mut o) = (0usize, vec![]);
        while p + 8 <= d.len() {
            let n = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as u64;
            let t: [u8; 4] = d[p + 4..p + 8].try_into().unwrap();
            let n = if n == 1 { u64::from_be_bytes(d[p + 8..p + 16].try_into().unwrap()) } else { n };
            o.push((t, n));
            p += n as usize
        }
        assert_eq!(p, d.len(), "boxes must tile the file");
        o
    }
    /// Layout and chunk offsets for in-memory, reserved and shifted files.
    #[test]
    fn layouts() {
        let dir = std::env::temp_dir().join(format!("pn-mux-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, n, reserve, fast) in [
            ("mem", 100usize, 0u64, true),
            ("tail", 100, 0, false),
            ("bigfast", 5000, 1 << 20, true),
            ("shift", 5000, 64, true),
            ("noroom", 5000, 0, true),
            ("bigtail", 5000, 0, false),
        ] {
            let p = dir.join(name);
            let mut m = Muxer::create(&p, Brand::Mp4, fast, reserve, Taken::Fail).unwrap();
            let mut t = Track::new(Media::Video { w: 16, h: 16 }, 600, 10);
            t.entry = bx(b"test", [0; 8]);
            m.tracks.push(t);
            let mut a = Track::new(Media::Audio, 48000, 1);
            a.entry = bx(b"test", [0; 8]);
            a.fixed = Some(4);
            m.tracks.push(a);
            let payload = |i: usize| vec![(i % 251) as u8; 8000 + i % 7];
            for i in 0..n {
                m.sample(0, &payload(i), i as i64 * 10, i % 12 == 0).unwrap();
                if i % 3 == 0 {
                    m.frames(1, &vec![0xAA; 4 * 100]).unwrap()
                }
            }
            let (size, at) = m.finish().unwrap();
            assert_eq!(at, p);
            let d = std::fs::read(&p).unwrap();
            assert_eq!(d.len() as u64, size);
            let s = sizes(&d);
            assert_eq!(s[0].0, *b"ftyp");
            assert_eq!(s.iter().position(|b| b.0 == *b"moov") < s.iter().position(|b| b.0 == *b"mdat"), fast, "{name}");
            // walk the chunk tables of the first track
            let find = |from: usize, t: &[u8]| from + d[from..].windows(4).position(|w| w == t).unwrap();
            let at32 = |o: usize| u32::from_be_bytes(d[o..o + 4].try_into().unwrap()) as usize;
            let (stsc, stsz, stco) = (find(0, b"stsc") + 4, find(0, b"stsz") + 4, find(0, b"stco") + 4);
            let chunks = at32(stco + 4);
            let mut i = 0;
            for c in 0..chunks {
                let runs = at32(stsc + 4);
                let r = (0..runs).rev().find(|r| at32(stsc + 8 + r * 12) <= c + 1).unwrap();
                let mut o = at32(stco + 8 + c * 4);
                for _ in 0..at32(stsc + 8 + r * 12 + 4) {
                    let n = at32(stsz + 12 + i * 4);
                    assert!(d[o..o + n] == payload(i)[..], "{name}: sample {i}");
                    o += n;
                    i += 1
                }
            }
            assert_eq!(i, n);
        }
        // nothing is left behind by an abandoned writer
        let p = dir.join("gone");
        drop(Muxer::create(&p, Brand::Mov, true, 0, Taken::Fail).unwrap());
        assert!(!p.exists());
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("part")).count(),
            0
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Without an encoder: the muxer alone, on a disk that fills up.
    /// Light levels are corrected where they are: in memory, and after the file went to disk and the media data moved.
    #[test]
    fn light_levels_in_place() {
        let dir = std::env::temp_dir().join(format!("pn-mux-light-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for big in [false, true] {
            let p = dir.join(format!("{big}.mov"));
            let mut m = Muxer::create(&p, Brand::Mov, true, 4096, Taken::Replace).unwrap();
            let mut t = Track::new(Media::Video { w: 64, h: 64 }, 600, 20);
            t.entry = bx(b"test", bx(b"clli", [9, 9, 9, 9]));
            m.tracks.push(t);
            let mut s = vec![7u8; if big { 12 << 20 } else { 1000 }];
            s[100..104].copy_from_slice(&[9; 4]);
            for n in 0..5 {
                m.light_in_next(&[100]);
                m.sample(0, &s, n * 20, true).unwrap();
            }
            m.set_light([1, 2, 3, 4]).unwrap();
            m.finish().unwrap();
            let d = std::fs::read(&p).unwrap();
            let count = |x: &[u8]| d.windows(x.len()).filter(|w| *w == x).count();
            assert_eq!((count(&[7, 1, 2, 3, 4, 7]), count(&[9; 4]), count(b"clli\x01\x02\x03\x04")), (5, 0, 1), "{big}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// The movie takes its name at the very end, without an encoder: every state in which the place can be found then.
    #[test]
    fn the_name_at_the_end() {
        let dir = std::env::temp_dir().join(format!("pn-mux-name-{}", std::process::id()));
        let p = dir.join("a.mov");
        let put = |s: &[u8]| std::fs::write(&p, s).unwrap();
        type Happens<'a> = Box<dyn Fn() + 'a>;
        // (was one there, what happens while it is rendered, name at the end)
        let cases: Vec<(&str, bool, Happens, &str)> = vec![
            ("as it was", true, Box::new(|| {}), "a.mov"),
            ("nothing there", false, Box::new(|| {}), "a.mov"),
            ("gone", true, Box::new(|| std::fs::remove_file(&p).unwrap()), "a.mov"),
            ("came by another hand", false, Box::new(|| put(b"somebody's")), "a 2.mov"),
            ("written by another hand", true, Box::new(|| put(b"somebody's other")), "a 2.mov"),
            ("a recording of a camera came", false, Box::new(|| put(b"recording")), "a 2.mov"),
            ("a link came", true, Box::new(|| { std::fs::remove_file(&p).unwrap(); std::os::unix::fs::symlink("take.mov", &p).unwrap() }), "a 2.mov"),
            ("the folder was renamed", true, Box::new(|| std::fs::rename(&dir, dir.with_extension("moved")).unwrap()), "a 2.mov"),
        ];
        for (what, was, happens, name) in &cases {
            for d in [&dir, &dir.with_extension("moved")] {
                let _ = std::fs::remove_dir_all(d);
            }
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("take.mov"), b"the target of a link").unwrap();
            if *was {
                put(b"old")
            }
            let mut m = Muxer::create(&p, Brand::Mov, true, 0, Taken::Only(Seen::of(&p))).unwrap();
            let mut a = Track::new(Media::Audio, 48000, 1);
            a.fixed = Some(6);
            m.tracks.push(a);
            m.frames(0, &[0; 6 * 1000]).unwrap();
            happens();
            let before = std::fs::read(&p).ok();
            let (size, at) = m.finish().unwrap_or_else(|e| panic!("{what}: {e:#}"));
            assert_eq!(at.file_name().unwrap().to_str(), Some(*name), "{what}");
            assert!(size > 6000 && std::fs::metadata(&at).unwrap().len() == size, "{what}: the whole movie is there");
            if *name != "a.mov" {
                assert_eq!(std::fs::read(&p).ok(), before, "{what}: what is there stays");
                assert!(at.with_file_name("take.mov").exists());
            }
            assert_eq!(std::fs::read(at.with_file_name("take.mov")).unwrap(), b"the target of a link", "{what}");
        }
        for d in [&dir, &dir.with_extension("moved")] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    #[test]
    fn full_disk() {
        let dir = std::env::temp_dir().join(format!("pn-mux-full-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        pn_base::output::simulate_full(&dir, Some(40 << 20));
        let mut m = Muxer::create(&dir.join("a.mov"), Brand::Mov, true, 0, Taken::Fail).unwrap();
        let mut a = Track::new(Media::Audio, 48000, 1);
        a.fixed = Some(6);
        m.tracks.push(a);
        let e = (0..100).find_map(|_| m.frames(0, &vec![0; 6 * 200_000]).err()).expect("the disk is full");
        assert!(e.chain().any(|c| c.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull)), "{e:#}");
        drop(m);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing stays");
        pn_base::output::simulate_full(&dir, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
