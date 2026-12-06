//! An opened video track: file handle, sample table, presentation index and codec configuration. Immutable after opening.
use super::cf::FormatDesc;
use super::format::{self, Bits, Proto};
use super::ident::{self, Stamp};
use super::{intra, plain};
use super::nal::Codec;
use super::vt::{Data, SampleBuf};
use crate::{Fault, MediaError};
use parking_lot::Mutex;
use pn_base::*;
use pn_demux::{Container, FrameIndex, Framing, Kind, Reader, Sample, Track, VideoDesc};
use pn_model::VideoStream;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::Relaxed};

/// Identity of a file's contents as far as caches are concerned: a path and what lies there (`ident`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mtime_ns: i64,
    pub ends: u64,
}
impl FileId {
    /// Of a file, with the other files of its recording.
    /// Of a recording, also of one that is several files.
    pub fn of(path: &Path) -> Result<FileId> {
        Ok(FileId::with(path, ident::stamp(path)?))
    }
    pub fn of_alone(path: &Path) -> Result<FileId> {
        Ok(FileId::with(path, ident::alone(path)?))
    }
    pub fn with(path: &Path, s: Stamp) -> FileId {
        FileId { path: path.to_path_buf(), dev: s.dev, ino: s.ino, size: s.size, mtime_ns: s.mtime_ns, ends: s.ends }
    }
    /// Stable across runs.
    pub fn hash(&self) -> u64 {
        let mut h = hash64(self.path.as_os_str().as_encoded_bytes(), 0x706e);
        for v in [self.ino, self.size, self.mtime_ns as u64, self.ends] {
            h = hash64(&v.to_le_bytes(), h)
        }
        h
    }
}
/// Positional reads plus read-ahead advice. The handle is opened when needed and can be let go of: an open file keeps its volume from being
/// ejected. Reading goes on only while the file is the one that was opened.
pub struct File {
    /// Several when a recording is several files: one after the other, as if they were one.
    ids: Vec<FileId>,
    pub len: u64,
    h: Mutex<Option<Arc<Vec<std::fs::File>>>>,
}
impl File {
    pub fn open(p: &Path) -> Result<File> {
        File::joined(&[p.to_path_buf()])
    }
    pub fn joined(paths: &[PathBuf]) -> Result<File> {
        let ids: Vec<FileId> = paths.iter().map(|p| FileId::of_alone(p)).collect::<Result<_>>()?;
        Ok(File { len: ids.iter().map(|i| i.size).sum(), ids, h: Mutex::default() })
    }
    fn handle(&self) -> Result<Arc<Vec<std::fs::File>>> {
        let mut g = self.h.lock();
        if let Some(f) = &*g {
            return Ok(f.clone());
        }
        self.unchanged()?;
        let open = |id: &FileId| pn_base::bounded::open(&id.path).map(|f| f.0).with_context(|| format!("cannot open {}", id.path.display()));
        let f = Arc::new(self.ids.iter().map(open).collect::<Result<Vec<_>>>()?);
        *g = Some(f.clone());
        Ok(f)
    }
    pub fn unchanged(&self) -> Result<()> {
        for id in &self.ids {
            if FileId::of_alone(&id.path)? != *id {
                bail!(MediaError::new(Fault::Unreadable, format!("{} was exchanged or changed since it was opened", id.path.display())));
            }
        }
        Ok(())
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.ids.iter().map(|i| i.path.clone()).collect()
    }
    /// Which file holds a byte, where it is there, and how many of `n` are left in it.
    fn place(&self, off: u64, n: usize) -> Option<(usize, u64, usize)> {
        let mut at = off;
        for (i, id) in self.ids.iter().enumerate() {
            if at < id.size {
                return Some((i, at, (n as u64).min(id.size - at) as usize));
            }
            at -= id.size;
        }
        None
    }
    /// Close the handle until the next read.
    pub fn release(&self) {
        *self.h.lock() = None
    }
    pub fn read(&self, off: u64, n: usize) -> Result<Data> {
        if n == 0 || off.checked_add(n as u64).is_none_or(|e| e > self.len) {
            bail!(MediaError::new(Fault::Unreadable, format!("the file ends before the data at {off} (+{n})")));
        }
        let mut d = Data::new(n);
        self.read_into(off, d.bytes_mut())?;
        Ok(d)
    }
    pub fn read_into(&self, off: u64, buf: &mut [u8]) -> Result<()> {
        let h = self.handle()?;
        let mut g = 0;
        while g < buf.len() {
            let Some((i, at, n)) = self.place(off + g as u64, buf.len() - g) else {
                bail!(MediaError::new(Fault::Unreadable, format!("the file ends before the data at {off} (+{})", buf.len())))
            };
            h[i].read_exact_at(&mut buf[g..g + n], at).map_err(|e| {
                // a failing device or a lost share: the next try starts with a fresh handle
                self.release();
                anyhow!(MediaError::new(Fault::Unreadable, format!("reading {} bytes at {off}: {e}", buf.len())))
            })?;
            g += n;
        }
        Ok(())
    }
    /// Ask the kernel to bring a range into the page cache in the background.
    pub fn advise(&self, off: u64, n: u64) {
        let n = n.min(self.len.saturating_sub(off)).min(i32::MAX as u64 / 2);
        let (Ok(h), Some((i, at, n))) = (self.handle(), self.place(off, n as usize)) else { return };
        if n == 0 {
            return;
        }
        let mut r = libc::radvisory { ra_offset: at as libc::off_t, ra_count: n as i32 };
        // SAFETY: valid descriptor and struct; F_RDADVISE only reads it.
        unsafe { libc::fcntl(h[i].as_raw_fd(), libc::F_RDADVISE, &mut r) };
    }
}

/// Decoder configuration valid from decode-order sample `first` on. Nearly every track has exactly one.
pub struct Run {
    pub first: u32,
    pub fd: FormatDesc,
    pub bits: Bits,
    pub proto: Proto,
    pub codec: String,
    /// Output pixel formats to try; `chosen` is the one in use (0 = undecided).
    pub formats: Vec<u32>,
    pub chosen: AtomicU32,
}
pub struct VTrack {
    pub path: PathBuf,
    pub file: File,
    /// Files whose samples are not plain byte ranges (MPEG-TS, some Matroska) are read through the demuxer.
    gather: Option<Gather>,
    pub runs: Vec<Run>,
    pub samples: Arc<Vec<Sample>>,
    pub index: FrameIndex,
    pub desc: VideoDesc,
    pub info: VideoStream,
    pub timescale: i64,
    /// Decode-order sample -> presented frame, -1 when never shown.
    pub pres: Vec<i32>,
    /// (pts, sample) of every sync sample, by pts.
    sync: Vec<(i64, u32)>,
    /// Frames before this one precede the first decodable picture and repeat it.
    first_decodable: AtomicI64,
    /// Sync samples may be followed by pictures that need the GOP before them.
    open_gop: AtomicBool,
    /// Pounce decodes it, because the system does not.
    pub own: bool,
    /// AV1 or VP9 that Pounce decodes.
    pub soft: bool,
    /// Motion JPEG whose samples are two fields.
    pub paired: bool,
    /// Uncompressed pictures, and how they lie.
    pub plain_kind: Option<plain::Kind>,
}
/// A track read through the demuxer, with a container that holds nothing but the file handle.
struct Gather {
    t: Track,
    c: Mutex<Option<Arc<Container>>>,
}
impl Gather {
    fn read(&self, file: &File, s: &Sample) -> Result<Vec<u8>> {
        let c = {
            let mut g = self.c.lock();
            match &*g {
                Some(c) => c.clone(),
                None => {
                    file.unchanged()?;
                    let reader = Reader::joined(&file.paths())?;
                    let c = Arc::new(Container {
                        format: String::new(),
                        reader,
                        tracks: vec![],
                        meta: Default::default(),
                        duration: Time::ZERO,
                        blobs: vec![],
                    });
                    *g = Some(c.clone());
                    c
                }
            }
        };
        c.read_sample(&self.t, s).map_err(|e| {
            *self.c.lock() = None;
            anyhow!(MediaError::new(Fault::Unreadable, format!("{e:#}")))
        })
    }
}
/// None of the first key pictures is one that the system's decoder takes.
fn refused(c: &pn_demux::Container, t: &Track, file: &File, index: &FrameIndex, run: &Run, sure: bool) -> bool {
    asked(c, t, file, index, run, sure) == Some(false)
}
/// Whether the system's decoder takes one of the first key pictures. None: it has no decoder, or does not say.
fn asked(c: &pn_demux::Container, t: &Track, file: &File, index: &FrameIndex, run: &Run, sure: bool) -> Option<bool> {
    let mut said = None;
    for s in index.syncs.iter().filter_map(|i| t.samples.get(*i as usize)).take(3) {
        let data = if t.ts.is_some() { c.read_sample(t, s).ok().map(Data::from_vec) } else { file.read(s.offset, s.size as usize).ok() };
        let Some(data) = data else { continue };
        let data = match run.bits.framing {
            Framing::AnnexB => {
                let mut v = Vec::new();
                super::nal::annexb_to_prefixed(run.bits.codec, data.bytes(), &mut v);
                Data::from_vec(v)
            }
            _ => data,
        };
        let Ok(b) = SampleBuf::new(data, &run.fd, Time::ZERO, Time::ZERO, true) else { continue };
        match run.formats.first().and_then(|f| super::vt::takes(&run.fd, *f, &b, sure)) {
            Some(false) => said = Some(false),
            yes => return yes,
        }
    }
    said
}
impl VTrack {
    /// `stream`: n-th video track in file order.
    pub fn open(path: &Path, stream: u32) -> Result<VTrack> {
        let super::source::Opened { c, data } = super::source::open(path)?;
        let depth = stream.checked_sub(pn_model::around::DEPTH);
        let t = match depth {
            // what says how near everything is, beside the pictures
            Some(id) => c.tracks.iter().find(|t| t.id == id && t.video.is_some()).with_context(|| format!("{} has no recorded depth in track {id}", path.display()))?.clone(),
            None => c.nth(Kind::Video, stream).with_context(|| format!("{} has no video stream {stream}", path.display()))?.clone(),
        };
        let file = File::joined(&data)?;
        let index = pn_demux::frame_index(&t);
        ensure!(!index.frames.is_empty(), "video track has no frames");
        let first = |s: &Sample| -> Vec<u8> {
            // enough for parameter sets and the first slice header
            if t.ts.is_some() {
                c.read_sample(&t, s).unwrap_or_default()
            } else {
                file.read(s.offset, (s.size as usize).min(1 << 20)).map(|d| d.bytes().to_vec()).unwrap_or_default()
            }
        };
        if t.codec == "mpeg4" {
            // it would fail at every sample, and again in every decoder
            let heads = t
                .samples
                .iter()
                .take(16)
                .map(|s| file.read(s.offset, (s.size as usize).min(1 << 12)).map(|d| d.bytes().to_vec()).unwrap_or_default());
            if let Some(why) = super::avi::mpeg4_refused(t.atom("esds"), heads) {
                bail!(MediaError::new(Fault::Decoder, format!("{}: {why}", path.display())))
            }
        }
        if t.codec == "dnxuc" {
            // (Pounce reads it, or nothing does: what it does not read says so here, not as a decoder that the system lacks)
            match t.atoms.iter().find(|a| a.0 == plain::ATOM).map(|a| super::dnxuc::unread(&a.1)) {
                None => bail!(MediaError::new(Fault::Damaged, format!("{}: no picture in the DNxUncompressed sample", path.display()))),
                Some(Some(k)) => bail!(MediaError::new(Fault::Decoder, format!("{}: DNxUncompressed packed as '{}' is not read", path.display(), String::from_utf8_lossy(&k)))),
                Some(None) => {}
            }
        }
        let mut desc = t.video.clone().unwrap_or_default();
        desc.alpha |= format::hevc_alpha(&t);
        if depth.is_some() && desc.chroma == 0 {
            // (brightness alone: the colours beside it are grey)
            desc.chroma = 420
        }
        let sync = *index.syncs.first().unwrap_or(&0);
        let head = first(&t.samples[sync as usize]);
        let (fd, bits) = format::track_format(&t, &head)?;
        if desc.coded_w == 0 || desc.coded_h == 0 {
            (desc.coded_w, desc.coded_h) = format::dimensions(&fd)
        }
        if t.codec == "mjpeg" && desc.clap.is_none() {
            if let Some(c) = pn_demux::jpeg_size(&head).and_then(|s| super::avi::above(s, (desc.coded_w, desc.coded_h))) {
                (desc.coded_h, desc.clap) = (c[3] as u32 + c[1] as u32, Some(c));
            }
        }
        let main = |first, fd, bits| Run {
            first,
            fd,
            bits,
            proto: Proto { halved: t.codec.starts_with("mpeg") && desc.chroma == 420, ..Proto::new(&desc) },
            codec: t.codec.clone(),
            formats: format::output_formats(&t.codec, &desc),
            chosen: AtomicU32::new(0),
        };
        let mut runs = vec![];
        for r in &t.desc_runs {
            let at = t.samples.get(r.first as usize).context("configuration change beyond the end")?;
            let v = Track { fourcc: r.fourcc, codec: r.codec.clone(), atoms: r.atoms.clone(), framing: r.framing, ..t.clone() };
            let (fd, bits) = format::track_format(&v, &first(at))?;
            let (w, h) = format::dimensions(&fd);
            let mut run = main(r.first, fd, bits);
            if (w, h) != (desc.coded_w, desc.coded_h) && w > 0 && h > 0 {
                run.proto = Proto { halved: run.proto.halved, ..Proto::new(&VideoDesc { coded_w: w, coded_h: h, clap: None, ..desc.clone() }) }
            }
            (run.formats, run.codec) = (format::output_formats(&r.codec, &desc), r.codec.clone());
            runs.push(run)
        }
        if runs.is_empty() {
            runs.push(main(0, fd, bits))
        }
        let mut own = false;
        if let Some(kind) = pn_demux::rare_fields(&t.codec, &t.atoms) {
            let a = asked(&c, &t, &file, &index, &runs[0], false);
            if a != Some(true) {
                let picture = |s: &Sample| if t.ts.is_some() { c.read_sample(&t, s).ok() } else { file.read(s.offset, s.size as usize).ok().map(|d| d.bytes().to_vec()) };
                own = index.syncs.iter().take(3).any(|i| t.samples.get(*i as usize).and_then(picture).is_some_and(|d| intra::takes(&runs[0].bits, &d)));
            }
            if !own && a == Some(false) {
                let why = format!("interlaced H.264 of {kind} is not decoded by this Mac; Apple's Pro Video Formats or a media extension may add a decoder, and ProRes or DNxHR that another program makes of it is read");
                bail!(MediaError::new(Fault::Decoder, format!("{}: {why}", path.display())))
            }
        }
        // two fields in a sample, each a picture of its own
        let pair = (t.codec == "mjpeg")
            .then(|| t.samples.get(sync as usize).and_then(|s| file.read(s.offset, (s.size as usize).min(1 << 24)).ok()))
            .flatten()
            .and_then(|d| super::jpegs::fields(d.bytes()))
            .filter(|f| f.size.0 == desc.coded_w && f.size.1 < desc.coded_h && (desc.coded_h..desc.coded_h + 32).contains(&(f.size.1 * 2)));
        let paired = pair.is_some();
        if let Some(f) = pair {
            desc.interlaced = true;
            if let Some(lower) = f.lower {
                desc.top_field_first = !lower;
            }
        }
        // QuickTime Animation, which the system does not decode: Pounce's own (`pn_qtrle`); what it cannot show is refused here
        let animation = t.fourcc == *b"rle " && t.desc_runs.iter().all(|r| r.fourcc == *b"rle ");
        if animation {
            for r in &mut runs {
                if let Err(e) = pn_qtrle::Format::of(r.bits.sets.first().map_or(&[][..], Vec::as_slice)) {
                    bail!(MediaError::new(Fault::Decoder, format!("{}: {e}", path.display())))
                }
                r.codec = "qtrle".into();
            }
        }
        // a decoder that has none of these fails in ways that look like a passing trouble
        let soft = animation
            || matches!(t.codec.as_str(), "vp9" | "av1" | "ffv1")
            && runs.iter().all(|r| r.codec == t.codec)
            && (t.codec == "ffv1" || super::soft::needed(&t.codec) || super::soft::rare(&desc) && refused(&c, &t, &file, &index, &runs[0], true));
        own |= soft;
        let gather = (t.ts.is_some() || t.atom("icpf").is_some()).then(|| Gather { t: t.clone(), c: Mutex::default() });
        // an opened clip that nobody looks at holds no handle
        file.release();
        Ok(VTrack { own, soft, paired, ..Self::assemble(path, file, gather, runs, index, desc, &t) })
    }
    fn assemble(path: &Path, file: File, gather: Option<Gather>, runs: Vec<Run>, index: FrameIndex, desc: VideoDesc, t: &Track) -> VTrack {
        let samples = t.samples.clone();
        let mut pres = vec![-1i32; samples.len()];
        for (i, f) in index.frames.iter().enumerate() {
            if let Some(p) = pres.get_mut(f.0 as usize) {
                *p = i as i32
            }
        }
        let mut sync: Vec<(i64, u32)> = index.syncs.iter().filter_map(|s| samples.get(*s as usize).map(|x| (x.pts, *s))).collect();
        if sync.is_empty() && !samples.is_empty() {
            sync.push((samples[0].pts, 0))
        }
        sync.sort_unstable();
        let first = index.syncs.first().copied().unwrap_or(0);
        let info = video_info(t, &index, &desc, &samples);
        let me = VTrack {
            path: path.to_path_buf(),
            file,
            gather,
            runs,
            pres,
            sync,
            first_decodable: AtomicI64::new(0),
            timescale: t.timescale,
            samples,
            index,
            desc,
            info,
            open_gop: AtomicBool::new(t.open_gop.is_some()),
            own: false,
            soft: false,
            paired: false,
            plain_kind: plain::kind(&t.codec, &t.fourcc, &t.atoms),
        };
        // leading pictures of the first sync sample have nothing to refer to, unless it is an IDR picture (Sony XAVC): those are decodable
        if t.open_gop == Some(first) {
            me.skip_leading()
        }
        me
    }
    pub fn first_decodable(&self) -> i64 {
        self.first_decodable.load(Relaxed)
    }
    fn skip_leading(&self) {
        let first = self.index.syncs.first().copied().unwrap_or(0);
        let p = self.samples[first as usize].pts;
        let n = self.index.frames.partition_point(|f| self.samples[f.0 as usize].pts < p);
        if n < self.index.frames.len() {
            self.first_decodable.store(n as i64, Relaxed)
        }
    }
    /// Sample bytes as the decoder needs them (before framing conversion).
    pub fn read(&self, s: &Sample) -> Result<Data> {
        match &self.gather {
            Some(g) => Ok(Data::from_vec(g.read(&self.file, s)?)),
            None => self.file.read(s.offset, s.size as usize),
        }
    }
    /// Samples are plain ranges of the file.
    pub fn plain(&self) -> bool {
        self.gather.is_none()
    }
    /// Close file handles until the next read.
    pub fn release(&self) {
        self.file.release();
        if let Some(g) = &self.gather {
            *g.c.lock() = None
        }
    }
    /// The sync sample at or before `s` in decode order.
    pub fn sync_at(&self, s: u32) -> u32 {
        let k = self.index.syncs.partition_point(|x| *x <= s);
        if k == 0 { 0 } else { self.index.syncs[k - 1] }
    }
    /// First decode-order sample after `s` that starts afresh.
    pub fn next_sync(&self, s: u32) -> u32 {
        let k = self.index.syncs.partition_point(|x| *x <= s);
        self.index.syncs.get(k).copied().unwrap_or(self.samples.len() as u32)
    }
    /// Configuration in force at a decode-order sample.
    pub fn run_of(&self, sample: u32) -> usize {
        self.runs.partition_point(|r| r.first <= sample).saturating_sub(1)
    }
    /// Pictures after a sync sample that are shown before it may need the GOP before it.
    pub fn may_lead(&self) -> bool {
        self.open_gop.load(Relaxed) || self.runs.iter().any(|r| r.bits.codec != Codec::Other)
    }
    /// A sync sample turned out to be an open-GOP one although the container did not say so.
    pub fn found_open_gop(&self, sync: u32) {
        let p = self.samples[sync as usize].pts;
        let leading = self.samples[sync as usize + 1..].iter().take_while(|s| !s.sync).any(|s| s.pts < p);
        if !leading {
            return;
        }
        if self.index.syncs.first() == Some(&sync) {
            self.skip_leading()
        }
        if !self.open_gop.swap(true, Relaxed) {
            logi!("media", "{}: open GOP not declared by the container", self.path.display())
        }
    }
    pub fn frames(&self) -> i64 {
        self.index.frames.len() as i64
    }
    pub fn sample_of(&self, frame: i64) -> u32 {
        self.index.frames[frame as usize].0
    }
    pub fn pts(&self, frame: i64) -> Time {
        self.index.frames[frame as usize].1
    }
    pub fn dur(&self, frame: i64) -> Time {
        self.index.frames[frame as usize].2
    }
    pub fn intra(&self) -> bool {
        self.index.intra_only
    }
    /// Sync sample decoding must start from to reconstruct decode-order sample `s` exactly: the last one that precedes it both in decode
    /// and in presentation order (leading pictures of an open GOP need the previous GOP).
    pub fn start_for(&self, s: u32) -> u32 {
        if self.intra() {
            return s;
        }
        if !self.open_gop.load(Relaxed) {
            return self.index.sync_before(s);
        }
        let p = self.samples[s as usize].pts;
        let mut i = self.sync.partition_point(|x| x.0 <= p);
        while i > 0 {
            i -= 1;
            if self.sync[i].1 <= s {
                return self.sync[i].1;
            }
        }
        self.index.syncs.iter().copied().min().unwrap_or(0)
    }
    /// Frames [lo, hi) shown between the two sync pictures around `frame`: the unit of reverse decoding.
    pub fn segment(&self, frame: i64) -> (i64, i64) {
        if self.intra() {
            return (frame, frame + 1);
        }
        let p = self.samples[self.sample_of(frame) as usize].pts;
        let i = self.sync.partition_point(|x| x.0 <= p);
        let at = |pts: i64| self.index.frames.partition_point(|f| self.samples[f.0 as usize].pts < pts) as i64;
        let lo = if i == 0 { 0 } else { at(self.sync[i - 1].0) };
        let hi = if i == self.sync.len() { self.frames() } else { at(self.sync[i].0) };
        (lo, hi.max(lo + 1))
    }
    /// Frame of the sync picture at or before `frame` (or after it when `up`).
    pub fn sync_frame(&self, frame: i64, up: bool) -> Option<i64> {
        if self.intra() {
            return Some(frame);
        }
        let p = self.samples[self.sample_of(frame) as usize].pts;
        let i = self.sync.partition_point(|x| if up { x.0 < p } else { x.0 <= p });
        let mut it: Box<dyn Iterator<Item = usize>> = if up { Box::new(i..self.sync.len()) } else { Box::new((0..i).rev()) };
        it.find_map(|j| {
            let f = self.pres[self.sync[j].1 as usize];
            (f >= 0).then_some(f as i64)
        })
    }
    /// Average distance between sync pictures in frames.
    pub fn gop(&self) -> i64 {
        (self.frames() / self.sync.len().max(1) as i64).max(1)
    }
}
fn video_info(t: &Track, ix: &FrameIndex, v: &VideoDesc, samples: &[Sample]) -> VideoStream {
    let (cw, ch) = v.clap.map_or((v.coded_w as f64, v.coded_h as f64), |c| (c[2], c[3]));
    let par = if v.par.1 > 0 && v.par.0 > 0 { v.par.0 as f64 / v.par.1 as f64 } else { 1.0 };
    let (mut w, mut h) = ((cw * par).round() as u32, ch.round() as u32);
    if v.rotation % 180 == 90 {
        (w, h) = (h, w)
    }
    let bytes: u64 = samples.iter().map(|s| s.size as u64).sum();
    let secs = ix.duration.secs();
    VideoStream {
        spatial: v.spatial,
        stereo: v.stereo.filter(|_| v.spatial),
        projection: v.projection.clone(),
        track: t.id,
        codec: t.codec.clone(),
        profile: v.profile.clone(),
        fourcc: t.fourcc.iter().map(|c| *c as char).collect(),
        width: w,
        height: h,
        coded_w: v.coded_w,
        coded_h: v.coded_h,
        par,
        rotation: v.rotation,
        mirrored: v.mirrored,
        rate: ix.rate,
        vfr: ix.vfr,
        frames: ix.frames.len() as i64,
        duration: ix.duration,
        bit_depth: v.bit_depth,
        chroma: v.chroma,
        alpha: v.alpha,
        interlaced: v.interlaced,
        top_field_first: v.top_field_first,
        intra_only: ix.intra_only,
        raw: t.codec.starts_with("prores_raw"),
        bitrate: if secs > 0. { bytes as f64 * 8. / secs } else { 0. },
        tags: v.tags.clone(),
    }
}
