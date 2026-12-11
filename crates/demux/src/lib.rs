//! Container parsing in 100 % safe Rust: ISO-BMFF (MP4/MOV, incl. fragmented), MXF, Matroska/WebM, MPEG-TS, WAV/AIFF/CAF/FLAC/MP3.
//! Nothing here decodes; it produces sample tables, codec configuration, metadata and the log/gamut auto-detection.
//!
//! Opening is lazy: media payload is never read except the first bytes of a few samples. Hostile files cannot panic, hang or exhaust memory: every
//! read is bounds checked, counts are limited by the bytes that back them and by the file size (tests/fuzz.rs).
#![forbid(unsafe_code)]
use pn_base::*;
use pn_model::{ColorTags, MediaInfo};
use std::collections::BTreeMap;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind { Video, Audio, Timecode, Metadata, Other }

/// One access unit in DECODE order. Times are in track timescale units, already shifted so that the first presented frame after the
/// edit list starts at 0 (samples that only exist for decoding pre-roll may have negative pts).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sample { pub offset: u64, pub size: u32, pub dts: i64, pub pts: i64, pub dur: u32, pub sync: bool }

/// How access units are stored, so the decoder can hand VideoToolbox what it expects. Audio samples are always raw packets; PCM and other
/// constant-bitrate audio is coalesced into runs of `dur` frames (size = frames * bytes_per_frame); PCM runs are already cut to the edit list, while
/// compressed packets keep their pre-roll (negative pts) and padding (beyond `Track::duration`), which the decoder has to trim.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Framing { #[default] LengthPrefixed, AnnexB, Raw }

#[derive(Clone, Debug, Default)]
pub struct VideoDesc {
    pub coded_w: u32, pub coded_h: u32,
    /// Clean aperture (x, y, w, h) in coded pixels; None = full.
    pub clap: Option<[f64; 4]>,
    pub par: (u32, u32),
    /// Clockwise display rotation 0/90/180/270 and horizontal mirror, from the track matrix. The mirror applies to the coded picture, before rotating.
    pub rotation: u16, pub mirrored: bool,
    pub bit_depth: u8, pub chroma: u16, pub alpha: bool, pub interlaced: bool, pub top_field_first: bool,
    /// The file says that colours are multiplied with alpha (QuickTime graphics modes).
    pub premultiplied: bool,
    /// Apple HEVC stereo video: both eyes are in the stream.
    pub spatial: bool,
    /// Its first layer is the right eye.
    pub crossed: bool,
    /// How they were recorded, as far as the file says.
    pub stereo: Option<pn_model::around::Stereo>,
    /// What the picture shows of everything around: "equirect", "half_equirect"; "" = it is a picture.
    pub projection: String,
    /// The light that a movie of a sensor was balanced for, in kelvin; 0 = not said.
    pub raw_kelvin: u16,
    /// The container says what black and white are (MXF, Matroska).
    pub range_said: bool,
    pub tags: ColorTags, pub profile: String,
}
#[derive(Clone, Debug, Default)]
pub struct AudioDesc { pub sample_rate: f64, pub channels: u32, pub bits: u32, pub float: bool, pub big_endian: bool, pub signed: bool, pub bytes_per_frame: u32, pub frames_per_packet: u32, pub layout_tag: u32, pub cookie: Vec<u8> }

#[derive(Clone, Debug)]
pub struct Track {
    pub id: u32,
    pub kind: Kind,
    /// Sample entry FourCC ("hvc1", "avc1", "apch", "ap4h", "aprn", "av01", "vp09", "mp4a", "sowt", "lpcm", "in24", ...).
    pub fourcc: [u8; 4],
    /// Pounce codec id: "h264","hevc","prores_422_proxy","prores_422_lt","prores_422","prores_422_hq","prores_4444","prores_4444_xq","prores_raw","prores_raw_hq","av1","vp9","mpeg2","mjpeg","dnxhd","aac","pcm","alac","mp3","ac3","opus","flac",...
    pub codec: String,
    pub timescale: i64,
    pub samples: Arc<Vec<Sample>>,
    /// Codec configuration atoms by name: ("avcC", bytes), ("hvcC", ..), ("av1C", ..), ("vpcC", ..), ("dvcC", ..), ("colr", ..), ("mdcv", ..), ("clli", ..), ("fiel", ..).
    /// avcC/hvcC are synthesized from in-band parameter sets when the container has none. Markers: ("icpf", []) = Matroska ProRes without frame
    /// headers (use `read_sample`), ("content_encoding", []) = compressed Matroska payload that cannot be decoded directly.
    pub atoms: Vec<(String, Vec<u8>)>,
    pub framing: Framing,
    pub video: Option<VideoDesc>,
    pub audio: Option<AudioDesc>,
    pub language: String,
    /// Track start offset on the media clock (audio starting late, etc.). The media clock starts with the first frame of the first video track, so
    /// this is 0 there and can be NEGATIVE for audio that begins before the picture (drop that much). Samples do not include it, `FrameIndex` does.
    pub start: Time,
    pub duration: Time,
    /// Timecode tracks: (first frame number, rate, drop).
    pub timecode: Option<(i64, FrameRate, bool)>,
    /// First bytes of a metadata track sample, for detectors.
    pub meta_head: Vec<u8>,
    /// Video: decode-order index of the first sync sample (CRA, recovery point I) whose leading pictures need the previous GOP; None when all GOPs are
    /// closed or only have decodable leading pictures. See `FrameIndex::leading`.
    pub open_gop: Option<u32>,
    /// Rare: the decoder configuration changes inside the track. Empty when one sample entry is used throughout; otherwise sorted by `first` and the
    /// fields above describe the entry used by most samples.
    pub desc_runs: Vec<DescRun>,
    /// Sound in packets of a recording in several files: the first packet of every further file, and where its sound begins (on the clock of the
    /// samples). What the file before holds behind that is the filling of its last packet.
    pub joins: Vec<(usize, i64)>,
    /// Frame rate stated by the container or codec when timestamps are too coarse to tell (Matroska default duration, TS sequence headers).
    pub nominal_rate: Option<FrameRate>,
    /// MPEG-TS and Ogg: sample data is scattered over packets or pages, use `Container::read_sample`.
    pub ts: Option<TsLayout>,
}
pub use mpa::{MPEG_LATE, MpaFrames, mpa_frames, mpeg_sound};
pub use mpegts::TsLayout;
/// Configuration valid from decode-order sample `first` on.
#[derive(Clone, Debug)]
pub struct DescRun { pub first: u32, pub fourcc: [u8; 4], pub codec: String, pub atoms: Vec<(String, Vec<u8>)>, pub framing: Framing }
impl Track {
    pub fn atom(&self, name: &str) -> Option<&[u8]> { self.atoms.iter().find(|a| a.0 == name).map(|a| a.1.as_slice()) }
}
/// Presentation-order view of a video track.
#[derive(Clone, Debug, Default)]
pub struct FrameIndex {
    /// Presented frames in display order: (decode-order sample index, pts, duration).
    pub frames: Vec<(u32, Time, Time)>,
    /// Decode-order indices of sync samples, sorted.
    pub syncs: Vec<u32>,
    /// Open GOP only: decode-order indices (sorted) of leading pictures, which follow their sync sample in decode order but precede it in display
    /// order and reference the GOP before it. Skip them when decoding starts at that sync sample; `sync_before` already starts one GOP earlier
    /// for them. Empty for closed GOPs, including IDR pictures with decodable leading pictures (Sony XAVC).
    pub leading: Vec<u32>,
    pub rate: FrameRate, pub vfr: bool, pub duration: Time, pub intra_only: bool,
}
impl FrameIndex {
    /// Frame shown at media time t, clamped to the valid range; None when empty.
    pub fn at(&self, t: Time) -> Option<usize> { if self.frames.is_empty() { None } else { Some(self.frames.partition_point(|f| f.1 <= t).saturating_sub(1)) } }
    /// Sync sample (decode-order index) to start decoding from for a decode-order sample.
    pub fn sync_before(&self, sample: u32) -> u32 {
        let i = self.syncs.partition_point(|s| *s <= sample);
        let back = if i > 1 && self.leading.binary_search(&sample).is_ok() { 2 } else { 1 };
        if i == 0 { 0 } else { self.syncs[i - back] }
    }
}

/// Positional, thread-safe access to a file, or to several as if they were one.
#[derive(Clone, Debug)]
pub struct Reader { parts: Arc<Vec<(u64, std::fs::File)>>, pub len: u64 }
impl Reader {
    pub fn open(p: &Path) -> Result<Reader> { Reader::joined(&[p.to_path_buf()]) }
    /// The bytes of several files one after the other.
    pub fn joined(paths: &[std::path::PathBuf]) -> Result<Reader> {
        let (mut parts, mut len) = (vec![], 0u64);
        for p in paths {
            let (f, n) = pn_base::bounded::open(p).with_context(|| format!("cannot open {}", p.display()))?;
            parts.push((len, f));
            len += n;
        }
        Ok(Reader { parts: Arc::new(parts), len })
    }
    /// The number of the only file that it reads. None of several.
    pub(crate) fn alone(&self) -> Option<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        let [(_, f)] = &self.parts[..] else { return None };
        f.metadata().ok().map(|m| (m.dev(), m.ino()))
    }
    /// One read of at most what is left of the file that holds `off`.
    fn some(&self, off: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let i = self.parts.partition_point(|p| p.0 <= off).saturating_sub(1);
        let Some((start, f)) = self.parts.get(i) else { return Ok(0) };
        let n = match self.parts.get(i + 1) {
            Some(next) => (buf.len() as u64).min(next.0 - off) as usize,
            None => buf.len(),
        };
        f.read_at(&mut buf[..n], off - start)
    }
    pub fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<()> {
        let mut g = 0;
        while g < buf.len() {
            match self.some(off + g as u64, &mut buf[g..]) {
                Ok(0) => bail!("short read of {} bytes at {off}", buf.len()),
                Ok(k) => g += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e).with_context(|| format!("short read of {} bytes at {off}", buf.len())),
            }
        }
        Ok(())
    }
    pub fn read_vec(&self, off: u64, n: usize) -> Result<Vec<u8>> { ensure!(off.checked_add(n as u64).is_some_and(|e| e <= self.len), "read past end of file"); let mut v = vec![0; n]; self.read_at(off, &mut v)?; Ok(v) }
    /// Up to n bytes (shorter at EOF).
    pub fn read_some(&self, off: u64, n: usize) -> Vec<u8> { let n = n.min(self.len.saturating_sub(off) as usize); let mut v = vec![0; n]; let mut g = 0; while g < n { match self.some(off + g as u64, &mut v[g..]) { Ok(0) | Err(_) => break, Ok(k) => g += k } } v.truncate(g); v }
}

/// Does this file hold more (`len`: so many bytes) than it did when it was opened before? (media-growing: what is read of it is kept for the next time.)
pub(crate) fn grew(r: &Reader, len: u64) -> bool {
    static LEN: std::sync::Mutex<BTreeMap<(u64, u64), (u64, bool)>> = std::sync::Mutex::new(BTreeMap::new());
    let Some(id) = r.alone() else { return false };
    let mut g = LEN.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 10_000 {
        g.clear();
    }
    let was = g.get(&id).copied();
    let grows = was.is_some_and(|(n, grew)| n < len || grew && n == len);
    g.insert(id, (len, grows));
    grows
}

/// Header hopping: small reads with a little read-ahead, so that runs of tiny boxes do not cost one system call each.
pub(crate) struct Peek<'a> { r: &'a Reader, buf: Vec<u8>, at: u64, ahead: usize }
impl<'a> Peek<'a> {
    pub fn new(r: &'a Reader, ahead: usize) -> Self { Peek { r, buf: vec![], at: 0, ahead } }
    /// Up to n bytes at `pos` (fewer at the end of the file).
    pub fn get(&mut self, pos: u64, n: usize) -> &[u8] {
        let want = n.min(self.r.len.saturating_sub(pos) as usize);
        if pos < self.at || pos.saturating_add(want as u64) > self.at + self.buf.len() as u64 {
            self.buf = self.r.read_some(pos, self.ahead.max(n));
            self.at = pos;
        }
        let s = self.buf.get((pos - self.at) as usize..).unwrap_or(&[]);
        &s[..s.len().min(n)]
    }
}

pub struct Container {
    pub format: String,
    pub reader: Reader,
    pub tracks: Vec<Track>,
    /// Normalized metadata ("camera.make","camera.model","lens","iso","shutter","date","gps","encoder","com.apple.quicktime.*", ...).
    pub meta: BTreeMap<String, String>,
    pub duration: Time,
    /// Raw evidence blobs for color detection: ("nrtm.xml", ..), ("djmd", ..), ("nctg", ..), ("sidecar.xml", ..).
    pub blobs: Vec<(String, Vec<u8>)>,
}
impl Container {
    pub fn track(&self, id: u32) -> Option<&Track> { self.tracks.iter().find(|t| t.id == id) }
    /// Sample data exactly as the decoder needs it (gathers MPEG-TS payload, restores headers Matroska strips). For all other files this is a plain read
    /// of `offset`/`size`, which may also be done directly.
    pub fn read_sample(&self, t: &Track, s: &Sample) -> Result<Vec<u8>> {
        match t.ts {
            Some(l) if l.packet == 0 => ogg::read(&self.reader, t.atom(ogg::PAGES).unwrap_or(&[]), s.offset, s.size as usize),
            Some(l) => mpegts::read(&self.reader, l, s.offset, s.size as usize),
            None if t.atom("icpf").is_some() => Ok([&(s.size.saturating_add(8)).to_be_bytes()[..], b"icpf", &self.reader.read_vec(s.offset, s.size as usize)?].concat()),
            None => self.reader.read_vec(s.offset, s.size as usize),
        }
    }
    /// n-th video / audio track in file order.
    pub fn nth(&self, k: Kind, n: u32) -> Option<&Track> { self.tracks.iter().filter(|t| t.kind == k).nth(n as usize) }
}

mod audio;
mod avci;
mod bytes;
mod captions;
mod codec;
pub mod credentials;
mod detect;
pub mod dynamic;
pub mod flight;
mod index;
mod isobmff;
mod matroska;
mod meta;
mod mpa;
mod mpegts;
mod mxf;
pub mod ogg;
mod order;
pub mod around;
pub use audio::ac3_places;
/// The number by which WAV and AVI call sound means DTS.
pub fn audio_dts(tag: u16) -> bool { audio::DTS.contains(&tag) }
pub use codec::{ANIMATION, CineformHead, closed_group, aac_config, apply_cineform, apply_ffv1, av1_config, av1_sequence, cineform_header, dv_header};
/// How large a JPEG picture says it is.
pub fn jpeg_size(d: &[u8]) -> Option<(u32, u32)> {
    codec::jpeg_header(d).map(|x| (x.2, x.3))
}
/// Whether the upper field comes first in MPEG-2 that begins so; None of whole pictures.
pub fn mpeg2_upper_first(d: &[u8]) -> Option<bool> {
    codec::mpeg2_sequence(d).filter(|m| !m.progressive).map(|m| m.tff)
}
pub use order::rare_fields;
mod poly;
mod probe;
pub mod refs;
pub mod whole;
mod vendor;
pub mod motion;
pub mod spans;
pub mod texts;

/// Parse a file, with the other files of the recording (`spans`). CONTRACT — implemented by the demux engineer.
pub fn open(path: &Path) -> Result<Container> {
    let s = spans::spans(path);
    if s.several() {
        match spans::join(&s) {
            Ok(c) => return Ok(c),
            Err(e) => logw!("demux", "{}: {e:#}; read alone", path.display()),
        }
    }
    open_alone(path)
}
/// Parse one file.
pub(crate) fn open_alone(path: &Path) -> Result<Container> {
    let r = Reader::open(path)?;
    let h = r.read_some(0, 4096);
    let mut c = match h.get(4..8) {
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot" | b"uuid" | b"styp" | b"moof" | b"sidx" | b"meta" | b"udta") => isobmff::open(r)?,
        _ if h.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) => matroska::open(r)?,
        _ if h.starts_with(&[6, 14, 0x2b, 0x34]) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mxf")) => mxf::open(r)?,
        _ if h.starts_with(b"OggS") => ogg::open(r)?,
        _ if audio::known(&h) => audio::open(r, &h)?,
        _ => match mpegts::sniff(&h) {
            Some(l) => mpegts::open(r, l)?,
            None if audio::maybe_mp3(&r, &h) => audio::open(r, &h)?,
            None => bail!("unsupported container: {}", path.display()),
        },
    };
    vendor::finish(&mut c, path);
    Ok(c)
}
pub use detect::{Detected, detect};
/// Presentation index of a video track. CONTRACT.
pub use index::frame_index;
/// Full probe used on import (metadata, streams, timecode, detected color space). CONTRACT.
pub use probe::{fingerprint, layout_name, layout_of, probe};
