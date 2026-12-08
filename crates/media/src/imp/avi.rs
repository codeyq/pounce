//! AVI (RIFF and OpenDML): sample tables for camera and capture files. pn-demux does not read AVI, and AVFoundation misplaces frames at NTSC rates.
//!
//! Limits: AVI stores no presentation times, so H.264 with B-frames is refused. Safe code; every read is bounds checked.
#![forbid(unsafe_code)]
use super::{nal, plain};
use pn_base::*;
use pn_demux::{AudioDesc, Container, Framing, Kind, Reader, Sample, Track, VideoDesc};
use pn_model::ColorTags;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// Index entries a file of this length can hold at most (8 bytes each).
fn plausible(n: u64, r: &Reader) -> usize {
    n.min(r.len / 8) as usize
}
fn u16le(b: &[u8], p: usize) -> u16 {
    b.get(p..p + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}
fn u32le(b: &[u8], p: usize) -> u32 {
    b.get(p..p + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn fcc(b: &[u8], p: usize) -> [u8; 4] {
    b.get(p..p + 4).map_or([0; 4], |s| [s[0], s[1], s[2], s[3]])
}
#[derive(Copy, Clone, Debug, PartialEq)]
struct Chunk {
    offset: u64,
    size: u32,
    key: bool,
}
#[derive(Default)]
struct Stream {
    header: Vec<u8>,
    format: Vec<u8>,
    aspect: Option<(u32, u32)>,
    fields: u32,
    super_index: Vec<u64>,
    chunks: Vec<Chunk>,
    /// Changes of the palette, and how many pictures there are before each.
    palettes: Vec<(usize, Chunk)>,
}
#[derive(Default)]
struct Avi {
    streams: Vec<Stream>,
    /// Data ranges of the `movi` lists; `movi.0` is the position of the list type.
    movi: Vec<(u64, u64)>,
    idx1: Option<(u64, u64)>,
}
pub fn is_avi(r: &Reader) -> bool {
    let h = r.read_some(0, 12);
    h.starts_with(b"RIFF") && h.get(8..12) == Some(b"AVI ")
}
fn parse(r: &Reader) -> Result<Avi> {
    let mut a = Avi::default();
    let mut at = 0;
    while at + 12 <= r.len {
        let h = r.read_some(at, 12);
        if !h.starts_with(b"RIFF") || !matches!(&fcc(&h, 8), b"AVI " | b"AVIX") {
            break;
        }
        // writers that crashed leave the size at zero
        let size = u32le(&h, 4) as u64;
        let end = if size < 4 { r.len } else { (at + 8 + size).min(r.len) };
        let mut p = at + 12;
        while p + 8 <= end {
            let c = r.read_some(p, 12);
            let (id, size) = (fcc(&c, 0), u32le(&c, 4) as u64);
            // space that was reserved and not written
            if id == [0; 4] && size == 0 {
                break;
            }
            let stop = (p + 8 + size).min(r.len);
            match &id {
                b"LIST" if fcc(&c, 8) == *b"hdrl" => header(&r.read_some(p + 12, size.min(1 << 20) as usize), &mut a),
                // a list without a size runs to the end
                b"LIST" if fcc(&c, 8) == *b"movi" => a.movi.push((p + 8, if size < 4 { end } else { stop })),
                b"idx1" => a.idx1 = Some((p + 8, stop - (p + 8).min(stop))),
                _ => {}
            }
            if size == 0 && id == *b"LIST" {
                break;
            }
            p += 8 + size + (size & 1)
        }
        at = end + (end & 1)
    }
    ensure!(!a.streams.is_empty() && !a.movi.is_empty(), "AVI without streams");
    if open_dml(r, &mut a) {
        // (its indexes are of pictures alone)
        let mut b = Avi { streams: a.streams.iter().map(|_| Stream::default()).collect(), movi: a.movi.clone(), idx1: a.idx1 };
        idx1(r, &mut b);
        a.streams.iter_mut().zip(b.streams).for_each(|(s, o)| s.palettes = o.palettes);
    } else if !idx1(r, &mut a) {
        walk(r, &mut a)
    }
    Ok(a)
}
/// Chunks of a RIFF list held in memory: (id, data).
fn chunks(b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut p = 0;
    std::iter::from_fn(move || {
        let id = fcc(b, p);
        let size = u32le(b, p + 4) as usize;
        let d = b.get(p + 8..)?;
        p = p.saturating_add(8).saturating_add(size).saturating_add(size & 1);
        Some((id, &d[..size.min(d.len())]))
    })
}
fn header(b: &[u8], a: &mut Avi) {
    for (id, d) in chunks(b) {
        if id != *b"LIST" || fcc(d, 0) != *b"strl" {
            continue;
        }
        let mut s = Stream::default();
        for (id, d) in chunks(d.get(4..).unwrap_or(&[])) {
            match &id {
                b"strh" => s.header = d.to_vec(),
                b"strf" => s.format = d.to_vec(),
                b"indx" if d.get(3) == Some(&0) => {
                    let n = (u32le(d, 4) as usize).min(d.len() / 16);
                    s.super_index = (0..n)
                        .filter_map(|k| d.get(24 + k * 16..32 + k * 16))
                        .map(|e| u64::from_le_bytes(e.try_into().unwrap_or_default()))
                        .collect()
                }
                b"vprp" => {
                    let v = u32le(d, 20);
                    s.aspect = (v >> 16 > 0 && v & 0xffff > 0).then_some((v >> 16, v & 0xffff));
                    s.fields = u32le(d, 32)
                }
                _ => {}
            }
        }
        if a.streams.len() < 64 {
            a.streams.push(s)
        }
    }
}
impl Stream {
    /// A chunk of it as the index or the file has it: a picture, sound, or a change of the palette ("01pc").
    fn push(&mut self, id: [u8; 4], c: Chunk) {
        match &id[2..] {
            b"pc" | b"PC" => self.palettes.push((self.chunks.len(), c)),
            _ => self.chunks.push(c),
        }
    }
}
/// Stream number in a chunk id such as "01wb".
fn number(id: [u8; 4]) -> Option<usize> {
    (id[0].is_ascii_digit() && id[1].is_ascii_digit()).then(|| ((id[0] - b'0') * 10 + id[1] - b'0') as usize)
}
fn open_dml(r: &Reader, a: &mut Avi) -> bool {
    if a.streams.iter().all(|s| s.super_index.is_empty()) {
        return false;
    }
    // (a file holds no more chunks than it has room for their heads, however often and from how many streams it names one index)
    let mut left = plausible(u64::MAX, r);
    for s in &mut a.streams {
        for at in &s.super_index {
            let h = r.read_some(*at, 32);
            // standard index of chunks, two longs per entry
            if h.len() < 32 || h[10] != 0 || h[11] != 1 || u16le(&h, 8) != 2 {
                continue;
            }
            let n = plausible(u32le(&h, 12) as u64, r).min(left);
            left = left.saturating_sub(n);
            let base = u64::from_le_bytes(h[20..28].try_into().unwrap_or_default());
            let d = r.read_some(*at + 32, n * 8);
            s.chunks.extend(d.as_chunks::<8>().0.iter().map(|e| Chunk {
                offset: base.saturating_add(u32le(e, 0) as u64),
                size: u32le(e, 4) & 0x7fff_ffff,
                key: u32le(e, 4) >> 31 == 0,
            }))
        }
    }
    a.streams.iter().any(|s| !s.chunks.is_empty())
}
fn idx1(r: &Reader, a: &mut Avi) -> bool {
    let Some((at, len)) = a.idx1 else { return false };
    let d = r.read_some(at, len.min(1 << 30) as usize);
    let entries = d.as_chunks::<16>().0;
    let Some(first) = entries.iter().find(|e| number(fcc(*e, 0)).is_some()) else { return false };
    // offsets count from the list type or, in some files, from the start of the file
    let at_chunk = |base: u64| fcc(&r.read_some(base + u32le(first, 8) as u64, 4), 0) == fcc(first, 0);
    let base = if at_chunk(a.movi[0].0) {
        a.movi[0].0
    } else if at_chunk(0) {
        0
    } else {
        return false;
    };
    for e in entries {
        if let Some(s) = number(fcc(e, 0)).and_then(|n| a.streams.get_mut(n)) {
            s.push(fcc(e, 0), Chunk { offset: base + u32le(e, 8) as u64 + 8, size: u32le(e, 12), key: u32le(e, 4) & 0x10 != 0 })
        }
    }
    true
}
/// The next chunk after zeros, when it is not far.
fn zeros(r: &Reader, at: u64, to: u64) -> Option<u64> {
    const FAR: u64 = 64 << 20;
    let mut p = at;
    while p < to && p - at < FAR {
        let b = r.read_some(p, (1 << 20).min(to - p) as usize);
        if let Some(k) = b.iter().position(|x| *x != 0) {
            // chunks begin at even places
            return Some((p + k as u64 - from_even(p + k as u64, at)).max(at + 2));
        }
        if b.is_empty() {
            break;
        }
        p += b.len() as u64;
    }
    None
}
/// 1 when `p` is an odd number of bytes after `at`.
fn from_even(p: u64, at: u64) -> u64 {
    (p - at) & 1
}
/// No index (damaged or unfinished file): hop from chunk to chunk.
fn walk(r: &Reader, a: &mut Avi) {
    // (lists may say that they lie in one another: each place is walked once)
    let mut done = 0;
    for (from, to) in a.movi.clone() {
        let mut p = (from + 4).max(done);
        done = done.max(to);
        let (mut win, mut win_at) = (vec![], 0u64);
        while p + 8 <= to {
            // many small chunks are read at once
            if p < win_at || p + 12 > win_at + win.len() as u64 {
                (win, win_at) = (r.read_some(p, 4096), p);
            }
            let h = &win[((p - win_at) as usize).min(win.len())..];
            let (id, size) = (fcc(h, 0), u32le(h, 4) as u64);
            if id == [0; 4] && size == 0 {
                // space that was reserved, or lost sectors
                match zeros(r, p, to) {
                    Some(q) => p = q,
                    None => break,
                }
                continue;
            }
            if id == *b"LIST" && fcc(h, 8) == *b"rec " {
                p += 12;
                continue;
            }
            match number(id).and_then(|n| a.streams.get_mut(n)) {
                // key frames are found out from the data
                Some(s) => s.push(id, Chunk { offset: p + 8, size: size as u32, key: false }),
                None if matches!(&id, b"idx1" | b"RIFF") => break,
                None => {}
            }
            p += 8 + size + (size & 1)
        }
    }
}
/// The key of `MediaInfo::meta` under which a file says the pictures that are not read, and why.
pub const UNREAD: &str = "picture.unread";
pub fn open(path: &Path) -> Result<Container> {
    let r = Reader::open(path)?;
    let a = parse(&r)?;
    let mut tracks = vec![];
    let mut why = anyhow!("no streams");
    // pictures that are not read: said in the facts of the file (`undecoded` tells it on import)
    let mut unread = vec![];
    for (i, s) in a.streams.iter().enumerate() {
        let t = match &fcc(&s.header, 0) {
            // type 1 DV: picture and sound in one stream
            b"vids" | b"iavs" => video(&r, s, i as u32 + 1),
            b"auds" => audio(&r, s, i as u32 + 1),
            _ => continue,
        };
        match t {
            Ok(t) => {
                let within = if fcc(&s.header, 0) == *b"iavs" { dv_sound(&r, &t, a.streams.len() as u32 + 1) } else { vec![] };
                tracks.push(t);
                tracks.extend(within)
            }
            Err(e) => {
                logw!("media", "{}: stream {i} ignored: {e:#}", path.display());
                if fcc(&s.header, 0) != *b"auds" {
                    unread.push(format!("{e:#}"));
                }
                why = e
            }
        }
    }
    if tracks.is_empty() {
        return Err(why);
    }
    let duration = tracks.iter().map(|t| t.duration).max().unwrap_or_default();
    let mut meta = BTreeMap::new();
    if !unread.is_empty() {
        meta.insert(UNREAD.to_string(), unread.join("; "));
    }
    Ok(Container { format: "avi".into(), reader: r, tracks, meta, duration, blobs: vec![] })
}
pub(super) fn track(id: u32, kind: Kind, fourcc: [u8; 4], codec: &str, timescale: i64, samples: Vec<Sample>, duration: Time) -> Track {
    Track {
        id,
        kind,
        fourcc,
        codec: codec.into(),
        timescale,
        samples: Arc::new(samples),
        atoms: vec![],
        framing: Framing::Raw,
        video: None,
        audio: None,
        language: String::new(),
        start: Time::ZERO,
        duration,
        timecode: None,
        meta_head: vec![],
        open_gop: None,
        desc_runs: vec![],
        joins: vec![],
        nominal_rate: None,
        ts: None,
    }
}
fn video(r: &Reader, s: &Stream, id: u32) -> Result<Track> {
    let (mut w, mut h) = (u32le(&s.format, 4), u32le(&s.format, 8).cast_signed().unsigned_abs());
    // type 1 of DV has the header of DV and no picture's: its kind is that of the stream
    let compression = if fcc(&s.header, 0) == *b"iavs" { fcc(&s.header, 4) } else { fcc(&s.format, 16) };
    let (scale, rate) = (u32le(&s.header, 20).max(1) as i64, u32le(&s.header, 24) as i64);
    ensure!(rate > 0, "no frame rate");
    // an empty chunk repeats the picture before it. (Numbers of a file have no bounds but their bits: what has no room is as long as there is room)
    let at = |n: usize| (n as i64).saturating_mul(scale);
    let mut samples: Vec<Sample> = Vec::with_capacity(s.chunks.len());
    for (n, c) in s.chunks.iter().enumerate() {
        if c.size > 0 && c.offset.saturating_add(c.size as u64) <= r.len {
            samples.push(Sample {
                offset: c.offset,
                size: c.size,
                dts: at(n),
                pts: at(n),
                dur: scale as u32,
                sync: c.key,
            })
        } else if let Some(p) = samples.last_mut() {
            p.dur = p.dur.saturating_add(scale as u32)
        }
    }
    ensure!(!samples.is_empty(), "no frames");
    let duration = Time::from_scale(at(s.chunks.len()), rate);
    let head = |s: &Sample, n: usize| r.read_some(s.offset, (s.size as usize).min(n));
    let first = head(&samples[0], 1 << 16);
    let mut v =
        VideoDesc { par: (1, 1), bit_depth: 8, chroma: 420, interlaced: s.fields == 2, top_field_first: true, ..Default::default() };
    let mut atoms = vec![];
    let mut framing = Framing::Raw;
    let up = compression.map(|c| c.to_ascii_uppercase());
    let (codec, fourcc) = match &up {
        b"MJPG" | b"JPEG" | b"DMB1" | b"AVRN" | b"IJPG" => {
            let (sof_w, sof_h, chroma) = jpeg(&first).context("not a JPEG picture")?;
            // two fields per chunk, in the order of time
            v.interlaced = sof_h * 2 == h;
            if v.interlaced {
                let all = r.read_some(samples[0].offset, (samples[0].size as usize).min(1 << 24));
                let f = super::jpegs::fields(&all).filter(|f| f.size.1 == sof_h);
                let f = f.context("interlaced Motion-JPEG with one field in a chunk is not supported")?;
                v.top_field_first = f.lower != Some(true);
            } else if let Some(c) = above((sof_w, sof_h), (w, h)) {
                (h, v.clap) = (sof_h, Some(c));
            } else {
                h = sof_h;
            }
            (w, v.chroma) = (sof_w, chroma);
            v.tags = ColorTags { primaries: 1, transfer: 1, matrix: 6, full_range: true, ..v.tags };
            samples.iter_mut().for_each(|s| s.sync = true);
            ("mjpeg", *b"jpeg")
        }
        b"H264" | b"X264" | b"AVC1" | b"DAVC" | b"VSSH" => {
            if s.format.get(40) == Some(&1)
                && nal::parse_avcc(&s.format[40..]).is_some_and(|c| !c.1.is_empty())
                && !first.starts_with(&[0, 0, 1])
                && !first.starts_with(&[0, 0, 0, 1])
            {
                atoms.push(("avcC".to_string(), s.format[40..].to_vec()));
                framing = Framing::LengthPrefixed
            } else {
                framing = Framing::AnnexB
            }
            for s in samples.iter_mut() {
                let d = r.read_some(s.offset, (s.size as usize).min(4096));
                let nals: Vec<&[u8]> =
                    if framing == Framing::AnnexB { nal::AnnexB::new(&d).collect() } else { nal::Prefixed::new(&d, 4).collect() };
                ensure!(
                    !nals.iter().any(|n| nal::is_b_slice(n)),
                    "H.264 with B-frames in AVI has no display order; rewrap it as MP4 or MKV"
                );
                s.sync = nals.iter().any(|n| n[0] & 31 == 5)
            }
            ("h264", *b"avc1")
        }
        b"XVID" | b"DIVX" | b"DX50" | b"MP4V" | b"FMP4" | b"M4S2" | b"MP4S" | b"3IV2" => {
            let config = vol(&first).or_else(|| vol(s.format.get(40..)?)).context("MPEG-4 stream without a configuration")?;
            for s in samples.iter_mut() {
                let d = r.read_some(s.offset, (s.size as usize).min(1 << 14));
                let kinds: Vec<u8> = vops(&d).collect();
                ensure!(!kinds.contains(&2) && kinds.len() < 2, "{}", beyond_simple("B-frames"));
                s.sync = kinds.first() == Some(&0)
            }
            if let Some(tool) = tool_beyond_simple(&config) {
                bail!("{}", beyond_simple(tool))
            }
            atoms.push(("esds".to_string(), esds(&config)));
            ("mpeg4", *b"mp4v")
        }
        b"DVSD" | b"DVHD" | b"DV25" | b"CDVC" | b"DVC " | b"DVCP" | b"DVIS" | b"DV50" | b"DVPP" | b"DV5P" | b"DV5N" | b"DVH1" | b"DVH5" | b"DVH6" | b"AVDV" => {
            samples.iter_mut().for_each(|s| s.sync = true);
            v.interlaced = true;
            v.top_field_first = false;
            let pal = h == 576 || h == 0 && rate / scale == 25;
            (w, h) = (720, if pal { 576 } else { 480 });
            // the DSF and aspect bits of the first VAUX source control pack are not worth trusting: 4:3 unless the header says otherwise
            v.par = if pal { (16, 15) } else { (8, 9) };
            v.tags = ColorTags { primaries: if pal { 5 } else { 6 }, transfer: 1, matrix: 6, ..v.tags };
            match pn_demux::dv_header(&first) {
                Some(x) => {
                    (w, h) = (x.w, x.h);
                    v.interlaced = x.fields.is_some();
                    v.top_field_first = x.fields == Some(true);
                    if x.h > 576 {
                        // pixels are as wide as the picture is
                        let g = gcd(16 * h as u64, 9 * w as u64) as u32;
                        v.par = (16 * h / g, 9 * w / g);
                        v.tags = ColorTags { primaries: 1, transfer: 1, matrix: 1, ..v.tags };
                    }
                    ("dv", x.fourcc)
                }
                None => ("dv", if pal { *b"dvcp" } else { *b"dvc " }),
            }
        }
        b"FFV1" => {
            // (RFC 9043 4.3: the configuration record of version 3 follows the BITMAPINFOHEADER)
            if let Some(record) = s.format.get(40..).filter(|r| r.len() > 4) {
                atoms.push(("glbl".to_string(), record.to_vec()));
            }
            pn_demux::apply_ffv1(&mut v, atoms.iter().find(|a| a.0 == "glbl").map(|a| a.1.as_slice()), &first);
            ("ffv1", *b"FFV1")
        }
        b"CFHD" => {
            let c = pn_demux::cineform_header(&first).context("not a sample of CineForm")?;
            pn_demux::apply_cineform(&mut v, &c);
            // the second picture of a group is no picture by itself: its sample begins with the type 1 (`SAMPLE_TYPE_FRAME` of the SDK)
            for s in samples.iter_mut() {
                s.sync = c.frames != 2 || r.read_some(s.offset, 4).get(..4) != Some(&[0, 1, 0, 1]);
            }
            ("cineform", *b"CFHD")
        }
        b"V210" => {
            (v.bit_depth, v.chroma, v.interlaced) = (10, 422, s.fields == 2);
            ("v210", *b"v210")
        }
        // (UYNY and auv2 are UYVY, V422 is YUY2, P422 is 4:2:2 in planes, as FFmpeg reads these names: measured from outside, on the recordings of
        // samples.ffmpeg.org's V-codecs and on what `ffmpeg -vtag` writes)
        b"UYVY" | b"2VUY" | b"HDYC" | b"Y422" | b"UYNV" | b"UYNY" | b"AUV2" => {
            v.chroma = 422;
            ("uyvy", *b"2vuy")
        }
        b"YUY2" | b"YUYV" | b"YUVS" | b"YUNV" | b"V422" => {
            v.chroma = 422;
            ("yuyv", *b"yuvs")
        }
        b"P422" => {
            atoms.push(plain::Kind::Planes422.atom());
            v.chroma = 422;
            ("raw_video", *b"P422")
        }
        b"I420" | b"IYUV" | b"YV12" => {
            atoms.push(plain::Kind::Planes { v_first: up == *b"YV12" }.atom());
            ("raw_video", *b"I420")
        }
        // brightness alone, and red, green, blue, alpha (which is not looked at), from above
        b"Y800" | b"Y8  " | b"GREY" => {
            atoms.push(plain::Kind::Numbers { bits: 8, palette: Arc::new(std::array::from_fn(|n| [n as u8, n as u8, n as u8, 0])), below: false }.atom());
            v.chroma = 444;
            v.tags.full_range = true;
            ("raw_video", *b"raw ")
        }
        b"RGBA" => {
            atoms.push(plain::Kind::Masks { bytes: 4, masks: [0xff, 0xff00, 0xff_0000], below: false }.atom());
            v.chroma = 444;
            v.tags.full_range = true;
            ("raw_video", *b"raw ")
        }
        // RGB as Windows lays it out: lines from below, unless the height is negative
        [0, 0, 0, 0] | [3, 0, 0, 0] | b"DIB " | b"RGB " | b"RAW " if u16le(&s.format, 14) > 0 => {
            atoms.push(rgb(r, s, compression[0] == 3)?.atom());
            v.chroma = 444;
            v.tags.full_range = true;
            ("raw_video", *b"raw ")
        }
        _ => bail!("codec '{}' in AVI is not supported", called(compression)),
    };
    if matches!(codec, "v210" | "uyvy" | "yuyv" | "raw_video") {
        samples.iter_mut().for_each(|s| s.sync = true);
    }
    ensure!((16..=16384).contains(&w) && (16..=16384).contains(&h), "bad picture size {w}x{h}");
    if let Some((x, y)) = s.aspect {
        // display aspect -> pixel aspect
        let (a, b) = (x as u64 * h as u64, y as u64 * w as u64);
        let g = gcd(a, b).max(1);
        if a / g <= 10_000 && b / g <= 10_000 && (a as f64 / b as f64 - 1.).abs() > 0.01 {
            v.par = ((a / g) as u32, (b / g) as u32)
        }
    }
    // without an index nobody said which frames are key frames
    if !samples.iter().any(|s| s.sync) {
        samples[0].sync = true
    }
    (v.coded_w, v.coded_h) = (w, h);
    let mut t = track(id, Kind::Video, fourcc, codec, rate, samples, duration);
    (t.video, t.atoms, t.framing) = (Some(v), atoms, framing);
    Ok(t)
}
/// The sound inside of the pictures of DV: two channels, or twice two.
fn dv_sound(r: &Reader, v: &Track, id: u32) -> Vec<Track> {
    use super::audio::dv;
    let says = |s: &Sample, second: bool| {
        let half = dv::half(s.size as usize)?;
        dv::says(&r.read_some(s.offset + dv::place(half, second) as u64, 80), half)
    };
    let mut all = vec![];
    for second in [false, true] {
        // (a picture that is damaged says nothing)
        let Some(of) = v.samples.iter().take(100).filter_map(|s| says(s, second)).find(|x| x.heard && (x.twelve || !second)) else { continue };
        // (how many samples each picture has is found when it is read: one by one over a tape would take minutes on a disk that turns)
        let at = |pts: i64| Time::from_scale(pts, v.timescale).to_scale(of.rate as i64);
        let samples: Vec<Sample> = v.samples.iter().map(|s| Sample { offset: s.offset, size: s.size, pts: at(s.pts), dts: at(s.pts), dur: of.frames as u32, sync: true }).collect();
        let end = samples.last().map_or(0, |s| s.pts + s.dur as i64);
        let mut t = track(id + second as u32, Kind::Audio, *b"dv  ", "dv", of.rate as i64, samples, Time::from_scale(end, of.rate as i64));
        t.audio = Some(pn_demux::AudioDesc { sample_rate: of.rate as f64, channels: 2, bits: if of.twelve { 12 } else { 16 }, cookie: vec![second as u8], ..Default::default() });
        all.push(t)
    }
    all
}
/// What is shown of Motion JPEG that codes more lines than its file says, by fewer than 16: the lowest of them. Avid's of 525 lines codes 496 lines, the 486
/// that its file says and ten above them, which FFmpeg does not show (measured from outside on two recordings of Avid, in AVI and in a movie: its picture is
/// the lower 486 lines, to the code).
pub fn above((cw, ch): (u32, u32), (w, h): (u32, u32)) -> Option<[f64; 4]> {
    (cw == w && h > 0 && ch > h && ch - h < 16).then(|| [0., (ch - h) as f64, w as f64, h as f64])
}
/// What a picture is coded in, in words: the numbers of BITMAPINFOHEADER have names, four letters are told as they are, and anything else by its number.
fn called(c: [u8; 4]) -> String {
    match c {
        [1, 0, 0, 0] => "RLE8 (RGB packed by run lengths)".into(),
        [2, 0, 0, 0] => "RLE4 (RGB packed by run lengths)".into(),
        [4, 0, 0, 0] => "BI_JPEG".into(),
        [5, 0, 0, 0] => "BI_PNG".into(),
        c if c.iter().all(|b| (0x20..0x7f).contains(b)) => String::from_utf8_lossy(&c).into(),
        c => format!("0x{:08x}", u32::from_le_bytes(c)),
    }
}
/// Uncompressed RGB: how many bits a picture's points have, where red, green and blue lie in them, the palette that they are numbers of.
fn rgb(r: &Reader, s: &Stream, masked: bool) -> Result<plain::Kind> {
    let (bits, below) = (u16le(&s.format, 14), u32le(&s.format, 8).cast_signed() > 0);
    let masks = |m: [u32; 3]| {
        plain::Kind::masked(bits as usize / 8, m, below)
            .with_context(|| format!("RGB of {bits} bits with the masks {:x}, {:x} and {:x} in AVI is not supported", m[0], m[1], m[2]))
    };
    Ok(match bits {
        16 | 32 if masked => masks([0, 4, 8].map(|k| u32le(&s.format, 40 + k)))?,
        16 => masks([0x7c00, 0x3e0, 0x1f])?,
        24 | 32 => plain::Kind::Bgr { bytes: bits as usize / 8, below },
        1 | 2 | 4 | 8 => {
            let all = 1usize << bits;
            // (a number of colours of 0: all that there can be; they lie behind the header, however long it is)
            let n = match u32le(&s.format, 32) as usize {
                0 => all,
                n => n.min(all),
            };
            let colors = s.format.get((u32le(&s.format, 0) as usize).max(40)..).unwrap_or(&[]).as_chunks::<4>().0;
            let mut palette = [[0; 4]; 256];
            palette.iter_mut().zip(colors).take(n).for_each(|(o, c)| *o = *c);
            let mut known = !colors.is_empty();
            for (before, c) in &s.palettes {
                let was = palette;
                // the first one, how many (0: 256), and red, green, blue of each
                let d = r.read_some(c.offset, (c.size as usize).min(4 + 1024));
                let first = d.first().copied().unwrap_or(0) as usize;
                let n = match d.get(1) {
                    Some(0) => 256,
                    n => n.copied().unwrap_or(0) as usize,
                };
                for (o, e) in palette.iter_mut().skip(first).take(n).zip(d.get(4..).unwrap_or(&[]).as_chunks::<4>().0) {
                    *o = [e[2], e[1], e[0], 0];
                }
                let same = was.iter().zip(&palette).all(|(a, b)| a[..3] == b[..3]);
                ensure!(*before == 0 || same && known, "RGB of {bits} bits whose palette changes in AVI is not supported");
                known = true;
            }
            ensure!(known, "RGB of {bits} bits without a palette in AVI is not supported");
            plain::Kind::Numbers { bits: bits as usize, palette: Arc::new(palette), below }
        }
        _ => bail!("RGB of {bits} bits in AVI is not supported"),
    })
}
fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}
/// (width, height, chroma) of a baseline or progressive JPEG.
fn jpeg(d: &[u8]) -> Option<(u32, u32, u16)> {
    let mut p = 2;
    while d.starts_with(&[0xff, 0xd8]) {
        let (m, n) = (*d.get(p + 1)?, u16::from_be_bytes([*d.get(p + 2)?, *d.get(p + 3)?]) as usize);
        if d[p] != 0xff {
            return None;
        }
        if matches!(m, 0xc0..=0xc2) {
            let s = d.get(p + 4..p + 4 + 15)?;
            let (y, c) = (s[7], s.get(10).copied().unwrap_or(0x11));
            let chroma = match (y >> 4, y & 15, s[5]) {
                (2, 2, 3) if c == 0x11 => 420,
                (2, 1, 3) => 422,
                (2, 2, 3) => 422,
                _ => 444,
            };
            return Some((u16::from_be_bytes([s[3], s[4]]) as u32, u16::from_be_bytes([s[1], s[2]]) as u32, chroma));
        }
        p += 2 + n
    }
    None
}
fn beyond_simple(tool: &str) -> String {
    format!("MPEG-4 with {tool} (Advanced Simple Profile) cannot be decoded on this system")
}
/// What the system's MPEG-4 decoder does not have (it has the Simple Profile, whatever the label says), in a configuration.
fn tool_beyond_simple(config: &[u8]) -> Option<&'static str> {
    let at = start_codes(config).find(|(_, c)| (0x20..=0x2f).contains(c))?.0 + 4;
    let d = config.get(at..)?;
    let mut p = 0usize;
    let mut u = |n: usize| {
        (0..n).fold(0u32, |v, _| {
            let b = d.get(p / 8).map_or(0, |x| x >> (7 - p % 8) & 1);
            p += 1;
            v << 1 | b as u32
        })
    };
    u(9);
    let verid = if u(1) == 1 { (u(4), u(3)).0 } else { 1 };
    if u(4) == 15 {
        u(16);
    }
    if u(1) == 1 {
        u(3);
        if u(1) == 1 {
            (0..79).for_each(|_| drop(u(1)));
        }
    }
    if u(2) != 0 {
        return Some("shapes");
    }
    u(1);
    let res = u(16);
    u(1);
    if u(1) == 1 {
        u((32 - res.saturating_sub(1).leading_zeros()).max(1) as usize);
    }
    u(29);
    // interlaced, no overlapped motion compensation
    u(2);
    if u(if verid == 1 { 1 } else { 2 }) != 0 {
        return Some("sprites");
    }
    if u(1) == 1 {
        return Some("more than 8 bits");
    }
    if u(1) == 1 {
        return Some("MPEG quantisation");
    }
    (verid != 1 && u(1) == 1).then_some("quarter-pel motion")
}
/// Why the MPEG-4 of a track cannot be decoded here: its configuration, or the first pictures, say so.
pub fn mpeg4_refused<'a>(esds: Option<&[u8]>, first: impl Iterator<Item = Vec<u8>> + 'a) -> Option<String> {
    let mut first = first.peekable();
    let config = esds.and_then(vol).or_else(|| first.peek().and_then(|d| vol(d)));
    if let Some(t) = config.and_then(|c| tool_beyond_simple(&c)) {
        return Some(beyond_simple(t));
    }
    first.any(|d| vops(&d).any(|k| k == 2)).then(|| beyond_simple("B-frames"))
}
fn start_codes(d: &[u8]) -> impl Iterator<Item = (usize, u8)> {
    d.windows(4).enumerate().filter(|(_, w)| w[..3] == [0, 0, 1]).map(|(i, w)| (i, w[3]))
}
/// Everything before the first picture when it contains a video object layer.
fn vol(d: &[u8]) -> Option<Vec<u8>> {
    let end = start_codes(d).find(|(_, c)| matches!(c, 0xb3 | 0xb6)).map_or(d.len(), |x| x.0);
    start_codes(&d[..end]).any(|(_, c)| (0x20..=0x2f).contains(&c)).then(|| d[..end].to_vec())
}
/// Coding types of the pictures in a chunk: 0 I, 1 P, 2 B, 3 S.
fn vops(d: &[u8]) -> impl Iterator<Item = u8> {
    start_codes(d).filter(|(_, c)| *c == 0xb6).filter_map(|(i, _)| d.get(i + 4).map(|b| b >> 6))
}
fn esds(config: &[u8]) -> Vec<u8> {
    let n = config.len().min(100) as u8;
    let mut o = vec![0, 0, 0, 0, 3, 23 + n, 0, 0, 0, 4, 15 + n, 0x20, 0x11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, n];
    o.extend(&config[..n as usize]);
    o.extend([6, 1, 2]);
    o
}
fn audio(r: &Reader, s: &Stream, id: u32) -> Result<Track> {
    let f = &s.format;
    let (mut tag, channels, rate, block, bits) = (u16le(f, 0), u16le(f, 2) as u32, u32le(f, 4), u16le(f, 12) as u32, u16le(f, 14) as u32);
    ensure!((1..=64).contains(&channels) && (1000..=768_000).contains(&rate), "bad audio format");
    if tag == 0xfffe {
        tag = u16le(f, 24)
    }
    let mut a = AudioDesc { sample_rate: rate as f64, channels, bits, signed: bits > 8, ..Default::default() };
    let pcm = |codec: &str, a: AudioDesc| -> Track {
        let mut at = 0i64;
        let mut samples = Vec::with_capacity(s.chunks.len());
        for c in &s.chunks {
            let n = c.size / a.bytes_per_frame.max(1);
            if n > 0 {
                // (what lies behind the end is silent: its place is the end, not a number that nothing can be added to)
                samples.push(Sample { offset: c.offset.min(r.len), size: n * a.bytes_per_frame, dts: at, pts: at, dur: n, sync: true });
                at += n as i64
            }
        }
        let mut t = track(id, Kind::Audio, *b"sowt", codec, rate as i64, samples, Time::from_scale(at, rate as i64));
        t.audio = Some(a);
        t
    };
    let compressed = |codec: &str, fourcc: &[u8; 4], a: AudioDesc| -> Track {
        // byte-counted or chunk-counted, the header's length is in these units
        let (scale, per, len) = (u32le(&s.header, 20).max(1) as i64, u32le(&s.header, 24).max(1) as i64, u32le(&s.header, 32) as i64);
        // chunks of compressed audio do not line up with its packets: decoded as an elementary stream (see `elementary`)
        let mut t = track(id, Kind::Audio, *fourcc, codec, rate as i64, vec![], Time::from_scale(len.saturating_mul(scale), per));
        t.audio = Some(a);
        t
    };
    Ok(match tag {
        1 | 3 | 6 | 7 => {
            a.float = tag == 3;
            a.bytes_per_frame = if block > 0 { block } else { channels * bits.div_ceil(8) };
            a.frames_per_packet = 1;
            pcm(
                match tag {
                    6 => "alaw",
                    7 => "mulaw",
                    _ => "pcm",
                },
                a,
            )
        }
        0x55 => compressed("mp3", b".mp3", a),
        0x50 => compressed("mp2", b".mp2", a),
        0x2000 => compressed("ac3", b"ac-3", a),
        x if pn_demux::audio_dts(x) => compressed("dts", b"dtsc", a),
        _ => bail!("audio format 0x{tag:x} in AVI is not supported"),
    })
}
/// Compressed audio of the n-th audio stream as one byte stream, with the file extension its decoder expects.
pub fn elementary(path: &Path, stream: u32, mut sink: impl FnMut(&[u8]) -> Result<()>) -> Result<&'static str> {
    let r = Reader::open(path)?;
    let a = parse(&r)?;
    let s = a.streams.iter().filter(|s| fcc(&s.header, 0) == *b"auds").nth(stream as usize).context("no such audio stream")?;
    for c in &s.chunks {
        if c.offset.saturating_add(c.size as u64) <= r.len {
            sink(&r.read_vec(c.offset, c.size as usize)?)?
        }
    }
    Ok(match u16le(&s.format, 0) {
        0x2000 => "ac3",
        _ => "mp3",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_parsers() {
        assert_eq!(number(*b"07dc"), Some(7));
        assert_eq!(number(*b"ix00"), None);
        let mut j = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 17, 8, 1, 0x68, 2, 0x80, 3, 1, 0x21, 0, 2, 0x11, 1, 3, 0x11, 1];
        assert_eq!(jpeg(&j), Some((640, 360, 422)));
        j[19] = 0x22;
        assert_eq!(jpeg(&j), Some((640, 360, 420)));
        assert_eq!(jpeg(&j[..14]), None);
        let m = [0, 0, 1, 0xb0, 1, 0, 0, 1, 0x20, 8, 0, 0, 1, 0xb6, 0x10, 0, 0, 1, 0xb6, 0x90];
        assert_eq!(vol(&m).unwrap().len(), 10);
        assert_eq!(vops(&m).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(chunks(b"abcd\x02\0\0\0xy").map(|c| c.1.len()).collect::<Vec<_>>(), [2]);
    }
    fn chunk(id: &[u8; 4], d: &[u8]) -> Vec<u8> {
        let mut v = [&id[..], &(d.len() as u32).to_le_bytes(), d].concat();
        v.resize(v.len().next_multiple_of(2), 0);
        v
    }
    /// What a recorder that crashed leaves: no sizes, no index, and space that was reserved. Its frames are found, and at once.
    #[test]
    fn reserved_space_is_skipped() {
        let mut strh = b"vidsMJPG".to_vec();
        strh.resize(56, 0);
        let list = |id: &[u8; 4], d: &[u8]| chunk(b"LIST", &[&id[..], d].concat());
        let hdrl = list(b"hdrl", &list(b"strl", &[chunk(b"strh", &strh), chunk(b"strf", &[0; 40])].concat()));
        let frames = |n: u8| (0..n).flat_map(|i| chunk(b"00dc", &[i + 1; 1001])).collect::<Vec<u8>>();
        let head = [&b"RIFF\0\0\0\0AVI "[..], &hdrl, b"LIST\0\0\0\0movi", &frames(5)].concat();
        let f = std::env::temp_dir().join(format!("pn-zeros-{}.avi", std::process::id()));
        // zeros to the end; zeros of lost sectors between frames; far too many of them
        for (gap, more, want) in [(0u64, 0u8, 5), (4 << 30, 0, 5), (300 << 10, 3, 8), (2 << 30, 3, 5)] {
            std::fs::write(&f, &head).unwrap();
            let end = head.len() as u64 + gap;
            let h = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
            h.set_len(end).unwrap();
            std::os::unix::fs::FileExt::write_all_at(&h, &frames(more), end).unwrap();
            let t = std::time::Instant::now();
            let a = parse(&Reader::open(&f).unwrap()).unwrap();
            assert_eq!(a.streams[0].chunks.len(), want, "{gap}");
            assert!(t.elapsed() < std::time::Duration::from_secs(3), "{gap}: {:?}", t.elapsed());
        }
        std::fs::remove_file(f).unwrap();
    }
    /// Files that take much from few bytes: an index that is named forty thousand times, lists that lie in one another, chunks at places where nothing can be added
    /// to, pictures that are longer than there is room for.
    #[test]
    fn few_bytes_take_little() {
        let list = |id: &[u8; 4], d: &[u8]| chunk(b"LIST", &[&id[..], d].concat());
        let head = |streams: usize, kind: &[u8; 8], scale: u32, rate: u32, format: &[u8], index: &[u8]| {
            let mut strh = kind.to_vec();
            strh.resize(56, 0);
            strh[20..24].copy_from_slice(&scale.to_le_bytes());
            strh[24..28].copy_from_slice(&rate.to_le_bytes());
            let indx = if index.is_empty() { vec![] } else { chunk(b"indx", index) };
            list(b"hdrl", &list(b"strl", &[chunk(b"strh", &strh), chunk(b"strf", format), indx].concat()).repeat(streams))
        };
        let bitmap = [&40u32.to_le_bytes()[..], &32u32.to_le_bytes(), &32u32.to_le_bytes(), &[1, 0, 24, 0], &[0; 24]].concat();
        let f = std::env::temp_dir().join(format!("pn-little-{}.avi", std::process::id()));
        let written = |d: &[u8]| {
            std::fs::write(&f, d).unwrap();
            Reader::open(&f).unwrap()
        };
        let within = |t: std::time::Instant, what: &str| assert!(t.elapsed() < std::time::Duration::from_secs(5), "{what}: {:?}", t.elapsed());
        // one index of 4000 chunks, at the end of the file, named 5,000 times by each of eight streams
        let names = |at: u64| {
            let mut d = vec![4, 0, 0, 0];
            d.extend(5000u32.to_le_bytes());
            d.resize(24, 0);
            (0..5000).for_each(|_| d.extend([&at.to_le_bytes()[..], &[0; 8]].concat()));
            d
        };
        let movi = list(b"movi", &chunk(b"00db", &[7; 3072]));
        let file = |at: u64| [&b"RIFF\0\0\0\0AVI "[..], &head(8, b"vidsDIB ", 1, 25, &bitmap, &names(at)), &movi].concat();
        let at = file(0).len() as u64;
        let mut d = file(at);
        d.extend(b"ix00\0\0\0\0\x02\0\0\x01");
        d.extend(4000u32.to_le_bytes());
        d.extend([0; 4]);
        d.extend(at.to_le_bytes());
        d.extend([0; 4]);
        (0..4000u32).for_each(|k| d.extend([&k.to_le_bytes()[..], &3u32.to_le_bytes()].concat()));
        let t = std::time::Instant::now();
        let a = parse(&written(&d)).unwrap();
        let all: usize = a.streams.iter().map(|s| s.chunks.len()).sum();
        assert!(a.streams.len() == 8 && (4000..=d.len() / 8).contains(&all), "{all} of {}", d.len());
        within(t, "one index");
        // lists that are too short to be lists, each of which runs to the end of the file, with an empty chunk behind each
        let nested: Vec<u8> = (0..2000).flat_map(|_| *b"LIST\x03\0\0\0movi00db\0\0\0\0").collect();
        let d = [&b"RIFF\0\0\0\0AVI "[..], &head(1, b"vidsDIB ", 1, 25, &bitmap, &[]), &nested].concat();
        let t = std::time::Instant::now();
        let a = parse(&written(&d)).unwrap();
        assert!(a.movi.len() == 2000 && a.streams[0].chunks.len() == 2000, "{} lists, {} chunks", a.movi.len(), a.streams[0].chunks.len());
        within(t, "lists");
        // pictures, and sound at the last place of all
        let long = |scale: u32| Stream {
            header: { let mut h = b"vidsDIB ".to_vec(); h.resize(56, 0); h[20..24].copy_from_slice(&scale.to_le_bytes()); h[24] = 1; h },
            format: bitmap.clone(),
            chunks: [3072, 0, 0, 0, 3072].map(|size| Chunk { offset: 0, size, key: true }).to_vec(),
            ..Default::default()
        };
        let r = written(&[0; 4096]);
        for (scale, dur, next) in [(1, 4, 4), (0x4000_0000, u32::MAX, 0x1_0000_0000), (u32::MAX, u32::MAX, 4 * u32::MAX as i64)] {
            let t = video(&r, &long(scale), 1).unwrap();
            assert_eq!((t.samples[0].dur, t.samples[1].pts), (dur, next), "{scale}");
        }
        let sound = Stream { format: vec![1, 0, 2, 0, 0x80, 0xbb, 0, 0, 0, 0xee, 2, 0, 4, 0, 16, 0], chunks: vec![Chunk { offset: u64::MAX, size: u32::MAX, key: true }; 3], ..Default::default() };
        let t = audio(&r, &sound, 1).unwrap();
        assert!(t.samples.iter().all(|s| s.offset == r.len && s.offset.checked_add(s.size as u64).is_some()), "{:?}", t.samples);
        std::fs::remove_file(f).unwrap();
    }
}
