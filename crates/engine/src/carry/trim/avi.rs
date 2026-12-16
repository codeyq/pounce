//! Parts of AVI files without decoding: the chunks of the pictures of the part are copied as they are, sound in PCM is cut at the sample that belongs
//! to the first picture and at the one behind the last, the headers and the index are written anew. Only where every picture of the part is whole
//! by itself: by its kind (Motion JPEG, DV, pictures that are not compressed) or, of FFV1, by the key-frame flags of the index. Where pictures can
//! depend on each other, sound is compressed, the index is missing, damaged or of a kind that is not read here, the file is copied whole, and why
//! is said.
//!
//! Written from Microsoft's AVI RIFF File Reference (the RIFF form 'AVI '; the 'hdrl' list with AVIMAINHEADER 'avih' and, per stream, the 'strl'
//! list with AVISTREAMHEADER 'strh' and 'strf'; the 'movi' list and its chunks '##dc', '##db', '##wb', '##pc'; AVIOLDINDEX 'idx1': AVIIF_KEYFRAME,
//! offsets counted from the list type of 'movi'), WAVEFORMATEX and WAVEFORMATEXTENSIBLE of the Windows documentation (wFormatTag, nBlockAlign,
//! the sub format), and the OpenDML AVI File Format Extensions, version 1.02 (the 'odml' list with the extended header 'dmlh'; further RIFF forms
//! 'AVIX'; the super index 'indx', AVI_INDEX_OF_INDEXES; the standard index 'ix##', AVI_INDEX_OF_CHUNKS: offsets from qwBaseOffset to the data of
//! a chunk, bit 31 of its size set where it is no key frame; each RIFF form kept to about a gigabyte).
use pn_base::*;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// A RIFF form is kept below this; a part that is longer is written as OpenDML.
pub(super) const RIFF_MAX: u64 = 1 << 30;
/// Lists of headers, and chunks beside the pictures that are copied, are shorter than this.
const HEAD_MAX: u64 = 1 << 20;
/// AVIIF_KEYFRAME.
const KEY: u32 = 0x10;
/// AVIF_HASINDEX.
const HAS_INDEX: u32 = 0x10;
/// Slots of a super index: the forms of a part of up to this many gigabytes.
const SLOTS_MIN: usize = 4;

const DAMAGED: &str = "parts of it are damaged or missing";
const NO_INDEX: &str = "it has no index";
const DEPEND: &str = "its pictures there are not each whole by themselves";
const OTHER: &str = "it has other streams besides its pictures and its sound";

fn u16le(b: &[u8], p: usize) -> u16 {
    b.get(p..p + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}
fn u32le(b: &[u8], p: usize) -> u32 {
    b.get(p..p + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn u64le(b: &[u8], p: usize) -> u64 {
    b.get(p..p + 8).map_or(0, |s| u64::from_le_bytes(s.try_into().unwrap_or_default()))
}
fn fcc(b: &[u8], p: usize) -> [u8; 4] {
    b.get(p..p + 4).map_or([0; 4], |s| [s[0], s[1], s[2], s[3]])
}
/// Stream number of a chunk id such as "01wb".
fn number(id: [u8; 4]) -> Option<usize> {
    (id[0].is_ascii_digit() && id[1].is_ascii_digit()).then(|| ((id[0] - b'0') * 10 + id[1] - b'0') as usize)
}
/// Chunks of a list held in memory: (id, data). None: one runs over the end.
fn chunks(b: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    let (mut p, mut v) = (0usize, vec![]);
    while p + 8 <= b.len() {
        let (id, size) = (fcc(b, p), u32le(b, p + 4) as usize);
        let end = p.checked_add(8)?.checked_add(size)?;
        v.push((id, b.get(p + 8..end)?));
        p = end + (size & 1);
    }
    Some(v)
}
fn chunk(id: &[u8; 4], d: &[u8]) -> Vec<u8> {
    let mut v = [&id[..], &(d.len() as u32).to_le_bytes(), d].concat();
    if d.len() & 1 == 1 {
        v.push(0)
    }
    v
}
fn list(kind: &[u8; 4], d: &[u8]) -> Vec<u8> {
    chunk(b"LIST", &[&kind[..], d].concat())
}
fn readable(c: [u8; 4]) -> String {
    if c.iter().all(|b| (0x20..0x7f).contains(b)) {
        String::from_utf8_lossy(&c).trim().to_string()
    } else {
        format!("0x{:08x}", u32::from_le_bytes(c))
    }
}

#[derive(Clone, Copy, Debug)]
struct Chunk {
    /// Where its data begin; its head is the 8 bytes before.
    at: u64,
    size: u32,
    key: bool,
}
#[derive(Default)]
struct Stream {
    strh: Vec<u8>,
    strf: Vec<u8>,
    /// Further chunks of its 'strl' (a name, data of its codec, properties of the picture), whole.
    extra: Vec<Vec<u8>>,
    super_index: Vec<u64>,
    chunks: Vec<Chunk>,
    palette: bool,
}
impl Stream {
    fn kind(&self) -> [u8; 4] {
        fcc(&self.strh, 0)
    }
}
struct Avi {
    file: File,
    len: u64,
    avih: Vec<u8>,
    /// Chunks of 'hdrl' that are neither the main header, a stream nor 'odml', and of the first RIFF form that are neither 'hdrl', 'movi' nor 'idx1': whole.
    hdrl_other: Vec<Vec<u8>>,
    other: Vec<Vec<u8>>,
    streams: Vec<Stream>,
    /// Positions of the list types 'movi'.
    movi: Vec<u64>,
    idx1: Option<(u64, u64)>,
}
type Why<T> = std::result::Result<T, String>;

impl Avi {
    fn read(&self, at: u64, n: u64) -> Result<Vec<u8>> {
        let n = n.min(self.len.saturating_sub(at));
        let mut b = vec![0; n as usize];
        self.file.read_exact_at(&mut b, at)?;
        Ok(b)
    }
    fn open(path: &Path) -> Result<Why<Avi>> {
        let (file, len) = pn_base::bounded::open(path).map_err(|e| anyhow!("{}: {}", path.display(), crate::walk::why(&e)))?;
        let mut a = Avi { file, len, avih: vec![], hdrl_other: vec![], other: vec![], streams: vec![], movi: vec![], idx1: None };
        let (mut at, mut forms) = (0u64, 0);
        while at + 12 <= len {
            let h = a.read(at, 12)?;
            let kind = fcc(&h, 8);
            if h[..4] != *b"RIFF" || kind != if forms == 0 { *b"AVI " } else { *b"AVIX" } {
                break;
            }
            let size = u32le(&h, 4) as u64;
            if size < 4 || at + 8 + size > len {
                return Ok(Err(DAMAGED.into()));
            }
            let end = at + 8 + size;
            let mut p = at + 12;
            while p + 8 <= end {
                let c = a.read(p, 12)?;
                let (id, size) = (fcc(&c, 0), u32le(&c, 4) as u64);
                let stop = p + 8 + size;
                if stop > end {
                    return Ok(Err(DAMAGED.into()));
                }
                let kind = (id == *b"LIST").then(|| fcc(&c, 8));
                match (&id, kind) {
                    (b"LIST", Some(k)) if k == *b"hdrl" && forms == 0 => {
                        let b = if size > HEAD_MAX { vec![] } else { a.read(p + 12, size.saturating_sub(4))? };
                        if b.is_empty() || a.hdrl(&b).is_none() {
                            return Ok(Err(DAMAGED.into()));
                        }
                    }
                    (b"LIST", Some(k)) if k == *b"movi" => {
                        if size < 4 {
                            return Ok(Err(DAMAGED.into()));
                        }
                        a.movi.push(p + 8)
                    }
                    (b"idx1", _) if forms == 0 => a.idx1 = Some((p + 8, size)),
                    // (room that was kept free; the timecode of the first picture, which would not be that of the part)
                    (b"JUNK" | b"ISMP", _) => {}
                    (b"LIST", Some(k)) if k == *b"Tdat" => {}
                    _ if forms == 0 && size <= HEAD_MAX => a.other.push(a.read(p, 8 + size + (size & 1))?),
                    _ if forms == 0 => {
                        return Ok(Err(format!(
                            "it is written in a way that is not cut (a chunk '{}' of more than a megabyte)",
                            readable(id)
                        )));
                    }
                    _ => {}
                }
                p = stop + (size & 1);
            }
            forms += 1;
            at = end + (end & 1);
        }
        if a.avih.len() < 56 || a.streams.is_empty() || a.movi.is_empty() {
            return Ok(Err(DAMAGED.into()));
        }
        Ok(a.index()?.map(|()| a))
    }
    fn hdrl(&mut self, b: &[u8]) -> Option<()> {
        for (id, d) in chunks(b)? {
            match (&id, fcc(d, 0)) {
                (b"avih", _) => self.avih = d.to_vec(),
                (b"LIST", k) if k == *b"strl" => {
                    let mut s = Stream::default();
                    for (id, d) in chunks(d.get(4..)?)? {
                        match &id {
                            b"strh" => s.strh = d.to_vec(),
                            b"strf" => s.strf = d.to_vec(),
                            // (AVI_INDEX_OF_INDEXES)
                            b"indx" if d.get(3) == Some(&0) => {
                                let n = (u32le(d, 4) as usize).min(d.len() / 16);
                                s.super_index = (0..n).map(|k| u64le(d, 24 + k * 16)).collect()
                            }
                            b"indx" | b"JUNK" => {}
                            _ => s.extra.push(chunk(&id, d)),
                        }
                    }
                    if s.strh.len() < 56 || self.streams.len() >= 100 {
                        return None;
                    }
                    self.streams.push(s)
                }
                (b"LIST", k) if k == *b"odml" => {}
                (b"JUNK", _) => {}
                _ => self.hdrl_other.push(chunk(&id, d)),
            }
        }
        Some(())
    }
    /// The chunks of each stream as its index says: OpenDML's where there is one, else 'idx1'.
    fn index(&mut self) -> Result<Why<()>> {
        let len = self.len;
        if self.streams.iter().any(|s| !s.super_index.is_empty()) {
            for n in 0..self.streams.len() {
                for at in self.streams[n].super_index.clone() {
                    let h = self.read(at, 32)?;
                    // a standard index of chunks, two longs an entry
                    if h.len() < 32 || u16le(&h, 8) != 2 || h[10] != 0 || h[11] != 1 {
                        return Ok(Err("it is written in a way that is not cut (an OpenDML index of another kind)".into()));
                    }
                    let count = u32le(&h, 12) as u64;
                    if count > len / 8 || 24 + count * 8 > u32le(&h, 4) as u64 {
                        return Ok(Err(DAMAGED.into()));
                    }
                    let base = u64le(&h, 20);
                    let d = self.read(at + 32, count * 8)?;
                    if d.len() as u64 != count * 8 {
                        return Ok(Err(DAMAGED.into()));
                    }
                    self.streams[n].chunks.extend(d.chunks_exact(8).map(|e| Chunk {
                        at: base.saturating_add(u32le(e, 0) as u64),
                        size: u32le(e, 4) & 0x7fff_ffff,
                        key: u32le(e, 4) >> 31 == 0,
                    }))
                }
            }
            // (changes of the palette are named only by the old index)
            if let Some((at, n)) = self.idx1 {
                let d = self.read(at, n.min(1 << 30))?;
                for e in d.chunks_exact(16).filter(|e| matches!(&e[2..4], b"pc" | b"PC")) {
                    if let Some(s) = number(fcc(e, 0)).and_then(|n| self.streams.get_mut(n)) {
                        s.palette = true
                    }
                }
            }
            return Ok(Ok(()));
        }
        let Some((at, n)) = self.idx1 else { return Ok(Err(NO_INDEX.into())) };
        let d = self.read(at, n.min(1 << 30))?;
        let entries: Vec<&[u8]> = d.chunks_exact(16).collect();
        let Some(first) = entries.iter().find(|e| number(fcc(e, 0)).is_some()) else { return Ok(Err(NO_INDEX.into())) };
        // offsets count from the list type of 'movi' or, in some files, from the start of the file
        let at_chunk = |base: u64| -> Result<bool> { Ok(fcc(&self.read(base + u32le(first, 8) as u64, 4)?, 0) == fcc(first, 0)) };
        let base = if at_chunk(self.movi[0])? {
            self.movi[0]
        } else if at_chunk(0)? {
            0
        } else {
            return Ok(Err(DAMAGED.into()));
        };
        for e in entries {
            let id = fcc(e, 0);
            let Some(s) = number(id).and_then(|n| self.streams.get_mut(n)) else { continue };
            match &id[2..] {
                b"pc" | b"PC" => s.palette = true,
                _ => s.chunks.push(Chunk { at: base + u32le(e, 8) as u64 + 8, size: u32le(e, 12), key: u32le(e, 4) & KEY != 0 }),
            }
        }
        Ok(Ok(()))
    }
}

/// Kinds of pictures that are each whole by themselves (as Pounce reads AVI: Motion JPEG, DV, YUV and RGB that are not compressed).
fn whole_by_kind(c: [u8; 4]) -> bool {
    const ALL: [&[u8; 4]; 46] = [
        b"MJPG",
        b"JPEG",
        b"DMB1",
        b"AVRN",
        b"IJPG",
        b"DVSD",
        b"DVHD",
        b"DV25",
        b"CDVC",
        b"DVC ",
        b"DVCP",
        b"DVIS",
        b"DV50",
        b"DVPP",
        b"DV5P",
        b"DV5N",
        b"DVH1",
        b"DVH5",
        b"DVH6",
        b"AVDV",
        b"V210",
        b"UYVY",
        b"2VUY",
        b"HDYC",
        b"Y422",
        b"UYNV",
        b"UYNY",
        b"AUV2",
        b"YUY2",
        b"YUYV",
        b"YUVS",
        b"YUNV",
        b"V422",
        b"P422",
        b"I420",
        b"IYUV",
        b"YV12",
        b"Y800",
        b"Y8  ",
        b"GREY",
        b"RGBA",
        b"DIB ",
        b"RGB ",
        b"RAW ",
        &[0; 4],
        &[3, 0, 0, 0],
    ];
    ALL.contains(&&c.map(|b| b.to_ascii_uppercase()))
}

/// Sound in PCM: bytes of a sample of all channels, samples a second, the first sample of each chunk.
struct Pcm {
    stream: usize,
    block: u64,
    rate: i64,
    starts: Vec<i64>,
    total: i64,
}
/// What is cut: the stream of the pictures and its frames x..y, the samples p0..p1 of each stream of sound.
struct Cut {
    v: usize,
    x: usize,
    y: usize,
    sound: Vec<(Pcm, i64, i64)>,
}
/// A chunk of the part: of which stream, its id, where its data are taken from and how many.
#[derive(Clone, Copy)]
struct Piece {
    stream: usize,
    id: [u8; 4],
    src: u64,
    len: u32,
    /// Samples of sound, pictures.
    units: i64,
}
impl Avi {
    fn video(&self) -> Why<(usize, i64, i64, bool)> {
        let mut v = None;
        for (i, s) in self.streams.iter().enumerate() {
            if s.palette {
                return Err("it is written in a way that is not cut (a palette that changes)".into());
            }
            match &s.kind() {
                b"vids" | b"iavs" if !s.chunks.is_empty() => {
                    if v.is_some() {
                        return Err(OTHER.into());
                    }
                    v = Some(i)
                }
                b"vids" | b"iavs" | b"auds" => {}
                _ if !s.chunks.is_empty() => return Err(OTHER.into()),
                _ => {}
            }
        }
        let v = v.ok_or("none of its streams holds pictures")?;
        let s = &self.streams[v];
        // type 1 of DV says its kind in the header of the stream
        let kind = if s.kind() == *b"iavs" { fcc(&s.strh, 4) } else { fcc(&s.strf, 16) };
        let by_kind = whole_by_kind(kind);
        if !by_kind && kind.map(|b| b.to_ascii_uppercase()) != *b"FFV1" {
            return Err(format!("its pictures ({}) can depend on each other", readable(kind)));
        }
        let (scale, rate) = (u32le(&s.strh, 20).max(1) as i64, u32le(&s.strh, 24) as i64);
        if rate <= 0 {
            return Err(DAMAGED.into());
        }
        Ok((v, scale, rate, by_kind))
    }
    fn sound(&self) -> Why<Vec<Pcm>> {
        let mut all = vec![];
        for (i, s) in self.streams.iter().enumerate().filter(|(_, s)| s.kind() == *b"auds" && !s.chunks.is_empty()) {
            let f = &s.strf;
            let mut tag = u16le(f, 0);
            if tag == 0xfffe {
                // WAVE_FORMAT_EXTENSIBLE: the first two bytes of the sub format
                tag = u16le(f, 24)
            }
            if ![1, 3, 6, 7].contains(&tag) {
                return Err(format!("its sound is compressed (format 0x{tag:04x}); sound is cut only where it is PCM"));
            }
            let (channels, rate, align, bits) = (u16le(f, 2) as u64, u32le(f, 4) as i64, u16le(f, 12) as u64, u16le(f, 14) as u64);
            let block = if align > 0 { align } else { channels * bits.div_ceil(8) };
            if block == 0 || rate <= 0 {
                return Err(DAMAGED.into());
            }
            let mut starts = Vec::with_capacity(s.chunks.len());
            let mut at = 0i64;
            for c in &s.chunks {
                starts.push(at);
                at += (c.size as u64 / block) as i64;
            }
            all.push(Pcm { stream: i, block, rate, starts, total: at });
        }
        Ok(all)
    }
    /// The frames that hold [a, b): from a picture that is there, whole pictures.
    fn frames(&self, (a, b): (Time, Time)) -> Why<(usize, i64, i64, usize, usize)> {
        let (v, scale, rate, by_kind) = self.video()?;
        let c = &self.streams[v].chunks;
        let n = c.len() as i64;
        let unit = scale.saturating_mul(FLICKS);
        let mut x = mul_div_floor(a.max(Time::ZERO).0, rate, unit).clamp(0, n) as usize;
        let y = (mul_div_floor((b - Time(1)).0, rate, unit) + 1).clamp(x as i64, n) as usize;
        // an empty chunk shows the picture before it
        while x > 0 && c.get(x).is_some_and(|c| c.size == 0) {
            x -= 1
        }
        if x >= y {
            return Err("nothing of it is used".into());
        }
        if (y - x) as f64 > n as f64 * super::WORTH {
            return Err("what is used is nearly all of it".into());
        }
        if c[x..y].iter().any(|c| c.size > 0 && !(by_kind || c.key)) {
            return Err(DEPEND.into());
        }
        if c[x..y].iter().any(|c| c.at < 8 || c.at + c.size as u64 > self.len) {
            return Err(DAMAGED.into());
        }
        Ok((v, scale, rate, x, y))
    }
    fn cut(&self, w: (Time, Time)) -> Why<Cut> {
        let (v, scale, rate, x, y) = self.frames(w)?;
        let t = |n: usize| Time::from_scale(n as i64 * scale, rate);
        let (from, to) = (t(x), t(y));
        let sound = self.sound()?.into_iter().map(|p| {
            let at = |t: Time| mul_div(t.0, p.rate, FLICKS).clamp(0, p.total);
            let (p0, p1) = (at(from), at(to));
            (p, p0, p1.max(p0))
        });
        Ok(Cut { v, x, y, sound: sound.collect() })
    }
    /// The chunks of the part, in the order of the file; their heads are read and have to be what the index says.
    fn pieces(&self, c: &Cut) -> Result<Why<Vec<Piece>>> {
        // (the chunk that a piece is of: where its data are, how long it is)
        let mut v: Vec<(u64, u32, Piece)> = vec![];
        for k in c.x..c.y {
            let ch = self.streams[c.v].chunks[k];
            v.push((ch.at, ch.size, Piece { stream: c.v, id: [0; 4], src: ch.at, len: ch.size, units: 1 }));
        }
        for (p, p0, p1) in &c.sound {
            for (ch, s0) in self.streams[p.stream].chunks.iter().zip(&p.starts) {
                let n = (ch.size as u64 / p.block) as i64;
                let (lo, hi) = ((*s0).max(*p0), (s0 + n).min(*p1));
                if lo < hi {
                    if ch.at < 8 || ch.at + ch.size as u64 > self.len {
                        return Ok(Err(DAMAGED.into()));
                    }
                    let skip = (lo - s0) as u64 * p.block;
                    v.push((
                        ch.at,
                        ch.size,
                        Piece { stream: p.stream, id: [0; 4], src: ch.at + skip, len: ((hi - lo) as u64 * p.block) as u32, units: hi - lo },
                    ));
                }
            }
        }
        v.sort_by_key(|x| x.0);
        let mut out = Vec::with_capacity(v.len());
        for (at, size, mut p) in v {
            let h = self.read(at - 8, 8)?;
            if h.len() < 8 || number(fcc(&h, 0)) != Some(p.stream) || u32le(&h, 4) != size {
                return Ok(Err(DAMAGED.into()));
            }
            p.id = fcc(&h, 0);
            out.push(p)
        }
        Ok(Ok(out))
    }
}

/// Whole frames of an AVI file that hold [a, b), with its sound in step; or why it is copied whole.
pub(super) fn plan(path: &Path, w: (Time, Time)) -> Result<Why<(Time, Time)>> {
    let a = match Avi::open(path) {
        Ok(Ok(a)) => a,
        Ok(Err(why)) => return Ok(Err(format!("{why}: it is copied whole"))),
        Err(e) => return Ok(Err(format!("it cannot be read ({e:#}): it is copied whole"))),
    };
    let c = match a.cut(w) {
        Ok(c) => c,
        Err(why) => return Ok(Err(format!("{why}: it is copied whole"))),
    };
    if let Err(why) = a.pieces(&c)? {
        return Ok(Err(format!("{why}: it is copied whole")));
    }
    let (_, scale, rate, _) = a.video().map_err(|e| anyhow!(e))?;
    let t = |n: usize| Time::from_scale(n as i64 * scale, rate);
    Ok(Ok((t(c.x), t(c.y))))
}

pub(super) fn write(src: &Path, dst: &Path, part: (Time, Time), step: &mut dyn FnMut(f64) -> Result<()>) -> Result<()> {
    write_with(src, dst, part, RIFF_MAX, step)
}
/// The same, with RIFF forms of at most `limit` bytes.
pub(super) fn write_with(
    src: &Path,
    dst: &Path,
    (from, to): (Time, Time),
    limit: u64,
    step: &mut dyn FnMut(f64) -> Result<()>,
) -> Result<()> {
    let cannot = |why: String| anyhow!("{} cannot be cut: {why}", src.display());
    let a = Avi::open(src)?.map_err(cannot)?;
    let c = a.cut((from, to)).map_err(cannot)?;
    let (_, scale, rate, _) = a.video().map_err(cannot)?;
    let t = |n: usize| Time::from_scale(n as i64 * scale, rate);
    ensure!((t(c.x), t(c.y)) == (from, to), "{} cannot be cut there: the part does not begin and end with its frames", src.display());
    let pieces = a.pieces(&c)?.map_err(cannot)?;
    let l = Layout::new(&a, &pieces, limit);
    let out = Output::create(dst, Taken::Fail)?;
    let mut w = Seq { out: &out, at: 0, buf: Vec::with_capacity(4 << 20) };
    let total: u64 = pieces.iter().map(|p| p.len as u64).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut data = vec![];
    for (f, form) in l.forms.iter().enumerate() {
        w.put(b"RIFF")?;
        w.put(&((form.end - form.at - 8) as u32).to_le_bytes())?;
        w.put(if f == 0 { b"AVI " } else { b"AVIX" })?;
        if f == 0 {
            w.put(&l.hdrl(&a, &c, &pieces))?;
            for o in &a.other {
                w.put(o)?;
            }
        }
        w.put(b"LIST")?;
        w.put(&((form.movi_end - form.movi) as u32).to_le_bytes())?;
        w.put(b"movi")?;
        for k in form.pieces.clone() {
            let p = pieces[k];
            debug_assert_eq!(w.pos(), l.heads[k]);
            data.resize(p.len as usize, 0);
            a.file.read_exact_at(&mut data, p.src).with_context(|| format!("cannot read {}", src.display()))?;
            w.put(&p.id)?;
            w.put(&p.len.to_le_bytes())?;
            w.put(&data)?;
            if p.len & 1 == 1 {
                w.put(&[0])?;
            }
            done += p.len as u64;
            step(done as f64 / total as f64)?;
        }
        if l.odml {
            for (s, at) in &form.ix {
                debug_assert_eq!(w.pos(), *at);
                w.put(&l.ix(*s, form, &pieces))?;
            }
        }
        if f == 0 {
            // (the old index, of what the first form holds)
            let mut d = Vec::with_capacity(form.pieces.len() * 16);
            for k in form.pieces.clone() {
                let p = pieces[k];
                d.extend(p.id);
                d.extend(if p.len > 0 { KEY } else { 0 }.to_le_bytes());
                d.extend(((l.heads[k] - form.movi) as u32).to_le_bytes());
                d.extend(p.len.to_le_bytes());
            }
            w.put(&chunk(b"idx1", &d))?;
        }
        debug_assert_eq!(w.pos(), form.end);
    }
    w.flush()?;
    out.commit()?;
    Ok(())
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
        let n = self.buf.len() as u64;
        self.out.write_all_at(&self.buf, self.at).with_context(|| format!("cannot write {}", self.out.path().display()))?;
        self.at += n;
        self.buf.clear();
        Ok(())
    }
}
/// A RIFF form of the part: where it begins and ends, its list 'movi' (the position of its type) and where that ends, its pieces, the standard
/// indexes at its end (stream, position).
struct Form {
    at: u64,
    end: u64,
    movi: u64,
    movi_end: u64,
    pieces: std::ops::Range<usize>,
    ix: Vec<(usize, u64)>,
}
struct Layout {
    odml: bool,
    forms: Vec<Form>,
    /// Where the head of each piece is.
    heads: Vec<u64>,
    /// Slots of each super index.
    slots: usize,
    hdrl_len: u64,
}
impl Layout {
    fn new(a: &Avi, pieces: &[Piece], limit: u64) -> Layout {
        let other: u64 = a.other.iter().map(|o| o.len() as u64).sum();
        let streams = a.streams.len() as u64;
        let cost = |p: &Piece| 8 + p.len as u64 + (p.len & 1) as u64;
        // as AVI 1.0, when it fits into one form
        let one = 12 + Layout::hdrl_len(a, false, 0) + other + 12 + pieces.iter().map(cost).sum::<u64>() + 8 + 16 * pieces.len() as u64;
        let mut slots = SLOTS_MIN;
        loop {
            let odml = one > limit;
            let head = 12 + Layout::hdrl_len(a, odml, slots) + other;
            // forms: greedy, each below the limit with its indexes
            let mut ranges = vec![];
            let (mut first, mut size) = (0usize, head + 12 + 8 + 32 * streams);
            for (k, p) in pieces.iter().enumerate() {
                let more = cost(p) + 8 + if ranges.is_empty() { 16 } else { 0 };
                if odml && k > first && size + more > limit {
                    ranges.push(first..k);
                    (first, size) = (k, 12 + 12 + 32 * streams);
                }
                size += more;
            }
            ranges.push(first..pieces.len());
            if !odml || ranges.len() <= slots {
                return Layout::place(a, pieces, odml, ranges, if odml { slots } else { 0 }, head - 12 - other);
            }
            slots = ranges.len();
        }
    }
    fn place(a: &Avi, pieces: &[Piece], odml: bool, ranges: Vec<std::ops::Range<usize>>, slots: usize, hdrl_len: u64) -> Layout {
        let other: u64 = a.other.iter().map(|o| o.len() as u64).sum();
        let mut heads = vec![0; pieces.len()];
        let mut forms = vec![];
        let mut pos = 0u64;
        for (f, r) in ranges.into_iter().enumerate() {
            let at = pos;
            pos += 12;
            if f == 0 {
                pos += hdrl_len + other;
            }
            let movi = pos + 8;
            pos += 12;
            for k in r.clone() {
                heads[k] = pos;
                pos += 8 + pieces[k].len as u64 + (pieces[k].len & 1) as u64;
            }
            let mut ix = vec![];
            if odml {
                for s in 0..a.streams.len() {
                    let n = r.clone().filter(|k| pieces[*k].stream == s).count() as u64;
                    if n > 0 {
                        ix.push((s, pos));
                        pos += 8 + 24 + 8 * n;
                    }
                }
            }
            let movi_end = pos;
            if f == 0 {
                pos += 8 + 16 * r.len() as u64;
            }
            forms.push(Form { at, end: pos, movi, movi_end, pieces: r, ix });
        }
        Layout { odml, forms, heads, slots, hdrl_len }
    }
    /// How long 'hdrl' is: the list with the main header, the streams with their headers, OpenDML's lists.
    fn hdrl_len(a: &Avi, odml: bool, slots: usize) -> u64 {
        let pad = |n: u64| n + (n & 1);
        let mut n = 12 + 8 + 56;
        for s in &a.streams {
            n += 12 + 8 + pad(s.strh.len() as u64) + 8 + pad(s.strf.len() as u64) + s.extra.iter().map(|e| e.len() as u64).sum::<u64>();
            if odml {
                n += 8 + 24 + 16 * slots as u64;
            }
        }
        if odml {
            n += 12 + 8 + 248;
        }
        n + a.hdrl_other.iter().map(|o| o.len() as u64).sum::<u64>()
    }
    fn hdrl(&self, a: &Avi, c: &Cut, pieces: &[Piece]) -> Vec<u8> {
        let frames_in = |r: &std::ops::Range<usize>| r.clone().filter(|k| pieces[*k].stream == c.v).count() as u32;
        let mut avih = a.avih[..56].to_vec();
        avih[16..20].copy_from_slice(&frames_in(&self.forms[0].pieces).to_le_bytes());
        let flags = u32le(&avih, 12) | HAS_INDEX;
        avih[12..16].copy_from_slice(&flags.to_le_bytes());
        let mut d = chunk(b"avih", &avih);
        for (i, s) in a.streams.iter().enumerate() {
            let mut strh = s.strh.clone();
            // its length, in the units of the stream (frames, or samples where the rate is that of the samples)
            let units: i64 = pieces.iter().filter(|p| p.stream == i).map(|p| p.units).sum();
            let length = match c.sound.iter().find(|x| x.0.stream == i) {
                Some((p, ..)) => mul_div(units, u32le(&strh, 24) as i64, u32le(&strh, 20).max(1) as i64 * p.rate),
                None if i == c.v => units,
                None => 0,
            };
            strh[28..32].copy_from_slice(&0u32.to_le_bytes());
            strh[32..36].copy_from_slice(&(length.clamp(0, u32::MAX as i64) as u32).to_le_bytes());
            let mut l = [chunk(b"strh", &strh), chunk(b"strf", &s.strf)].concat();
            if self.odml {
                l.extend(self.indx(i, pieces));
            }
            s.extra.iter().for_each(|e| l.extend(e));
            d.extend(list(b"strl", &l));
        }
        if self.odml {
            let mut h = vec![0u8; 248];
            h[..4].copy_from_slice(&(frames_in(&(0..pieces.len()))).to_le_bytes());
            d.extend(list(b"odml", &chunk(b"dmlh", &h)));
        }
        a.hdrl_other.iter().for_each(|o| d.extend(o));
        let l = list(b"hdrl", &d);
        debug_assert_eq!(l.len() as u64, self.hdrl_len);
        l
    }
    /// The super index of a stream: where its standard indexes are, how long they are and how much of the stream each names.
    fn indx(&self, s: usize, pieces: &[Piece]) -> Vec<u8> {
        let mut d = vec![4, 0, 0, 0];
        let used: Vec<(&Form, u64)> = self.forms.iter().filter_map(|f| Some((f, f.ix.iter().find(|x| x.0 == s)?.1))).collect();
        d.extend((used.len() as u32).to_le_bytes());
        d.extend(pieces.iter().find(|p| p.stream == s).map_or([0; 4], |p| p.id));
        d.extend([0; 12]);
        for (f, at) in &used {
            let n = f.pieces.clone().filter(|k| pieces[*k].stream == s).count() as u32;
            let units: i64 = f.pieces.clone().filter(|k| pieces[*k].stream == s).map(|k| pieces[k].units).sum();
            d.extend(at.to_le_bytes());
            d.extend((8 + 24 + 8 * n).to_le_bytes());
            d.extend((units.clamp(0, u32::MAX as i64) as u32).to_le_bytes());
        }
        d.resize(24 + 16 * self.slots, 0);
        chunk(b"indx", &d)
    }
    /// The standard index of a stream in a form.
    fn ix(&self, s: usize, f: &Form, pieces: &[Piece]) -> Vec<u8> {
        let mine: Vec<usize> = f.pieces.clone().filter(|k| pieces[*k].stream == s).collect();
        let mut d = vec![2, 0, 0, 1];
        d.extend((mine.len() as u32).to_le_bytes());
        d.extend(pieces[mine[0]].id);
        d.extend(f.movi.to_le_bytes());
        d.extend([0; 4]);
        for k in mine {
            let p = pieces[k];
            d.extend(((self.heads[k] + 8 - f.movi) as u32).to_le_bytes());
            d.extend(p.len.to_le_bytes());
        }
        let id = [b'i', b'x', b'0' + (s / 10) as u8, b'0' + (s % 10) as u8];
        chunk(&id, &d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kinds_and_names() {
        assert!(whole_by_kind(*b"mjpg") && whole_by_kind(*b"dvsd") && whole_by_kind([0; 4]));
        assert!(!whole_by_kind(*b"XVID") && !whole_by_kind(*b"H264") && !whole_by_kind(*b"FFV1"));
        assert_eq!(number(*b"01wb"), Some(1));
        assert_eq!(number(*b"ix00"), None);
        assert_eq!(chunks(b"abcd\x03\0\0\0xyz\0efgh\0\0\0\0").unwrap().iter().map(|c| c.1.len()).collect::<Vec<_>>(), [3, 0]);
        assert!(chunks(b"abcd\x09\0\0\0xyz").is_none());
        assert_eq!(chunk(b"abcd", b"x").len(), 10);
    }
    /// A part written as OpenDML (RIFF forms of 64 KiB here, of a gigabyte otherwise): its index of indexes and its standard indexes name what the
    /// original holds, byte for byte; Pounce and ffmpeg read the same pictures; and it is cut again by that index, as AVI 1.0.
    #[test]
    fn open_dml_is_written_and_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/trim-avi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.avi");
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
                "aevalsrc=sin(2*PI*(200+60*t)*t):s=48000:d=3",
            ])
            .args(["-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p", "-c:a", "pcm_s16le", "-shortest", "-threads", "2"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        if !made {
            pn_base::skips::missing("ffmpeg");
            return;
        }
        let r = FrameRate::new(25, 1);
        let part = plan(&src, (r.from_frame(12), r.from_frame(28))).unwrap().unwrap();
        assert_eq!(part, (r.from_frame(12), r.from_frame(28)));
        let odml = dir.join("odml.avi");
        // stopped: nothing is left, neither under its name nor beside it
        let mut n = 0;
        let stopped = write_with(&src, &odml, part, 64 << 10, &mut |_| {
            n += 1;
            if n > 5 { bail!("stopped") } else { Ok(()) }
        });
        assert!(stopped.is_err() && std::fs::read_dir(&dir).unwrap().count() == 1);
        write_with(&src, &odml, part, 64 << 10, &mut |_| Ok(())).unwrap();
        assert!(write_with(&src, &odml, part, 64 << 10, &mut |_| Ok(())).is_err(), "never over another file");
        let (a, b) = (Avi::open(&src).unwrap().unwrap(), Avi::open(&odml).unwrap().unwrap());
        assert!(b.movi.len() >= 3 && b.streams.iter().all(|s| !s.super_index.is_empty()), "{} forms", b.movi.len());
        let data = |a: &Avi, c: &Chunk| a.read(c.at, c.size as u64).unwrap();
        let (va, vb) = (&a.streams[0].chunks, &b.streams[0].chunks);
        assert_eq!(vb.len(), 16);
        for (x, y) in va[12..28].iter().zip(vb) {
            assert!(data(&a, x) == data(&b, y) && y.key);
        }
        // the sound from the sample of frame 12 to that of frame 28
        let pcm = |a: &Avi| a.streams[1].chunks.iter().flat_map(|c| data(a, c)).collect::<Vec<u8>>();
        let (sa, sb) = (pcm(&a), pcm(&b));
        assert_eq!(sb.len(), 16 * 1920 * 2);
        assert!(sb == sa[12 * 1920 * 2..28 * 1920 * 2]);
        // Pounce reads 16 frames, ffmpeg the same pictures
        let i = pn_media::probe(&odml).unwrap();
        assert_eq!(i.video[0].frames, 16);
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
        assert!(md5(&odml) == md5(&src)[12..28]);
        // cut again, by its OpenDML index
        let again = dir.join("again.avi");
        let p2 = plan(&odml, (r.from_frame(3), r.from_frame(6))).unwrap().unwrap();
        write_with(&odml, &again, p2, RIFF_MAX, &mut |_| Ok(())).unwrap();
        let c = Avi::open(&again).unwrap().unwrap();
        assert!(c.streams.iter().all(|s| s.super_index.is_empty()) && c.idx1.is_some() && c.movi.len() == 1, "as AVI 1.0");
        let vc = &c.streams[0].chunks;
        assert_eq!(vc.len(), 3);
        for (x, y) in va[15..18].iter().zip(vc) {
            assert!(data(&a, x) == data(&c, y));
        }
        for f in [&src, &odml, &again] {
            std::fs::remove_file(f).unwrap();
        }
        std::fs::remove_dir(&dir).unwrap();
    }

    /// Damaged files: refused or cut, never a panic, never an endless loop. Bytes of its headers, its index and anywhere are changed.
    #[test]
    fn damage_is_refused_or_cut() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/trim-avi-damage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.avi");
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
            .args(["-c:v", "mjpeg", "-q:v", "3", "-pix_fmt", "yuvj420p", "-c:a", "pcm_s16le", "-shortest", "-threads", "2"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        if !made {
            pn_base::skips::missing("ffmpeg");
            return;
        }
        let good = std::fs::read(&src).unwrap();
        let (bad, out) = (dir.join("bad.avi"), dir.join("out.avi"));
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
