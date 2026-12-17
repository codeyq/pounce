//! `MovieWriter`: hardware encoder -> bounded queue -> muxer thread. Appending blocks while too many frames are in flight.
use super::audio_enc::{self, Block, Summary};
use super::encoder::{self, Encoded, Encoder, Output};
use super::mux::{Brand, Media, Muxer, Out, Track, bx};
use super::parallel::{Split, Stitch};
use super::passes::{self, Kept};
use crate::imp::cf::{cmtime, os_err};
use crate::*;
use crossbeam_channel::{Receiver, Sender};
use parking_lot::{Condvar, Mutex};
use pn_base::sys::{self, Qos};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Seconds of audio per chunk.
const AUDIO_CHUNK: f64 = 0.5;
/// Frames inside the encoder at most, and how long it may be silent.
const IN_FLIGHT: usize = 48;
const SILENCE: Duration = Duration::from_secs(20);
/// Audio waiting for the video to catch up, at most.
const AUDIO_PENDING: usize = 64 << 20;
/// What an encoder gives back. (Tests have units that other programs made.)
enum Unit {
    Real(Encoded),
    /// Taken over from another movie as it is.
    Copied(super::through::Packet),
    #[cfg(test)]
    Made(tests::Made),
}
impl Unit {
    fn frame(&self) -> i64 {
        match self {
            Unit::Real(e) => e.frame,
            Unit::Copied(e) => e.frame,
            #[cfg(test)]
            Unit::Made(e) => e.frame,
        }
    }
    fn sync(&self) -> bool {
        match self {
            Unit::Real(e) => e.sync,
            Unit::Copied(e) => e.sync,
            #[cfg(test)]
            Unit::Made(e) => e.sync,
        }
    }
    fn atoms(&self) -> Vec<(String, Vec<u8>)> {
        match self {
            Unit::Real(e) => e.atoms(),
            Unit::Copied(e) => e.atoms.to_vec(),
            #[cfg(test)]
            Unit::Made(e) => e.atoms.clone(),
        }
    }
    fn with_bytes<R>(&self, f: impl FnOnce(&[u8]) -> R) -> Result<R> {
        match self {
            Unit::Real(e) => e.with_bytes(f),
            Unit::Copied(e) => Ok(f(&e.data)),
            #[cfg(test)]
            Unit::Made(e) => Ok(f(&e.data)),
        }
    }
}
/// An encoder as the writer uses it.
pub trait Machine: Send + Sync {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer>;
    fn encode(&self, frame: i64, pb: &PixelBuffer, pts: i64, unit: i64, scale: i64) -> Result<()>;
    /// Both eyes of a frame.
    fn encode_eyes(&self, frame: i64, left: &PixelBuffer, right: &PixelBuffer, pts: i64, unit: i64, scale: i64) -> Result<()> {
        let _ = (left, right, pts, unit, scale);
        bail!("this encoder takes one picture a frame: frame {frame} has two")
    }
    fn complete(&self) -> Result<()>;
    /// Nothing of it is in the hardware when this returns, and it goes on afterwards. (What is encoded by this program simply stands still.)
    fn rest(&self) -> Result<()> {
        Ok(())
    }
    /// Of two passes: one begins; one is over, and these frames (from, until) come again.
    fn begin_pass(&self, _last: bool) -> Result<()> {
        bail!("this encoder has one pass")
    }
    fn end_pass(&self, _last: bool, _unit: i64, _scale: i64) -> Result<Vec<(i64, i64)>> {
        bail!("this encoder has one pass")
    }
}
impl Machine for Encoder {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        Encoder::pixel_buffer(self)
    }
    fn encode(&self, frame: i64, pb: &PixelBuffer, pts: i64, unit: i64, scale: i64) -> Result<()> {
        // the clock of the file itself, so that nothing is rounded
        pn_gpu::autorelease(|| Encoder::encode(self, frame, pb, cmtime(pts, scale as i32), cmtime(unit, scale as i32)))
    }
    fn encode_eyes(&self, frame: i64, left: &PixelBuffer, right: &PixelBuffer, pts: i64, unit: i64, scale: i64) -> Result<()> {
        pn_gpu::autorelease(|| Encoder::encode_eyes(self, frame, left, right, cmtime(pts, scale as i32), cmtime(unit, scale as i32)))
    }
    fn complete(&self) -> Result<()> {
        Encoder::complete(self)
    }
    fn rest(&self) -> Result<()> {
        Encoder::complete(self)
    }
    fn begin_pass(&self, last: bool) -> Result<()> {
        Encoder::begin_pass(self, last)
    }
    fn end_pass(&self, last: bool, unit: i64, scale: i64) -> Result<Vec<(i64, i64)>> {
        let at = |t: objc2_core_media::CMTime| passes::frame_from(t.value, t.timescale, unit, scale);
        // (a part without an end has no length that could be added)
        Ok(Encoder::end_pass(self, last)?
            .into_iter()
            .map(|(from, len)| {
                // SAFETY: plain arithmetic of two times.
                let end = unsafe { from.add(len) };
                (at(from), at(end))
            })
            .filter(|r| r.0 < r.1)
            .collect())
    }
}
/// (for which segment, or which lane)
type Make = Box<dyn FnMut(i64) -> Result<Box<dyn Machine>> + Send>;
/// The encoders that work: each with its segment, and the frame that it has got last.
struct Lanes {
    split: Option<Split>,
    make: Make,
    open: Vec<(i64, Box<dyn Machine>, i64)>,
}
impl Lanes {
    /// The one that a frame goes to. Where there are several, an encoder is made for its segment; one whose segment is over gives everything it has
    /// before.
    fn of(&mut self, frame: i64) -> Result<&mut (i64, Box<dyn Machine>, i64)> {
        let (key, most) = match &self.split {
            None => (0, 1),
            // (an encoder of pictures that stand alone goes on)
            Some(s) if s.alone => (s.lane(frame) as i64, s.lanes as usize),
            Some(s) => (s.segment_of(frame), s.lanes as usize),
        };
        if let Some(i) = self.open.iter().position(|l| l.0 == key) {
            return Ok(&mut self.open[i]);
        }
        while self.open.len() >= most {
            // the oldest one, whose frames are all there
            let i = (0..self.open.len()).min_by_key(|i| self.open[*i].0).context("no encoder")?;
            self.open[i].1.complete()?;
            self.open.remove(i);
        }
        let m = (self.make)(key)?;
        self.open.push((key, m, i64::MIN));
        self.open.last_mut().context("no encoder")
    }
    fn complete(&mut self) -> Result<()> {
        self.open.sort_by_key(|l| l.0);
        self.open.iter().try_for_each(|l| l.1.complete())?;
        self.open.clear();
        Ok(())
    }
}
enum Msg {
    Video(Unit),
    Audio(usize, Block),
    Light([u8; 4]),
    /// Of two passes: the first one is over and these frames come again; or none do.
    Pass(Option<Vec<(i64, i64)>>),
    Finish(Vec<Summary>),
    /// Nothing of it is wanted.
    Cancel,
}
#[derive(Default)]
struct Flow {
    inflight: usize,
    limit: usize,
    /// Frames written so far: progress indicator for the stall detector.
    written: u64,
    /// What went wrong first, and which kind of I/O error it was.
    error: Option<(String, Option<std::io::ErrorKind>)>,
}
fn io_kind(e: &AnyError) -> Option<std::io::ErrorKind> {
    e.chain().find_map(|c| c.downcast_ref::<std::io::Error>()).map(std::io::Error::kind)
}
impl Flow {
    /// The error as what it was: callers tell a full disk from a broken encoder.
    fn check(&self) -> Result<()> {
        match &self.error {
            Some((e, Some(k))) => Err(std::io::Error::new(*k, e.clone()).into()),
            Some((e, None)) => bail!("{e}"),
            None => Ok(()),
        }
    }
}
struct Shared {
    st: Mutex<Flow>,
    cv: Condvar,
    tx: Sender<Msg>,
}
impl Shared {
    fn fail(&self, e: String) {
        self.st.lock().error.get_or_insert((e, None));
        self.cv.notify_all();
    }
    fn fail_with(&self, e: &AnyError) {
        self.st.lock().error.get_or_insert((format!("{e:#}"), io_kind(e)));
        self.cv.notify_all();
    }
    fn check(&self) -> Result<()> {
        self.st.lock().check()
    }
}
impl Output for Shared {
    fn encoded(&self, r: std::result::Result<Encoded, i32>) {
        match r {
            // the queue is longer than the in-flight limit, so this never waits; a closed queue means the muxer failed
            Ok(e) => {
                let _ = self.tx.send(Msg::Video(Unit::Real(e)));
            }
            Err(s) => self.fail(format!("the video encoder failed: {}", os_err(s))),
        }
    }
}
impl super::soft_enc::Feed for Shared {
    fn came(&self, p: super::through::Packet) {
        let _ = self.tx.send(Msg::Video(Unit::Copied(p)));
    }
}
pub struct Writer {
    enc: Option<Lanes>,
    audio: Vec<Stream>,
    sh: Arc<Shared>,
    mux: Option<(std::thread::JoinHandle<()>, Receiver<Result<(u64, PathBuf)>>)>,
    scale: i64,
    unit: i64,
    /// Samples of a piece of sound.
    chunk: usize,
    /// Frames inside of encoders at most.
    most: usize,
    /// Of two passes: which one it is (1, 2; 3 = both are over). 0: there is one, and nothing is kept.
    pass: u8,
}
struct Stream {
    enc: audio_enc::Encoder,
    /// Interleaved audio waiting to fill a chunk.
    pending: Vec<f32>,
    channels: usize,
}
/// (timescale, frame duration) of a frame rate: exact and fine enough for players that round.
pub fn timebase(r: FrameRate) -> (u32, u32) {
    let (n, d) = (r.num as u64, r.den as u64);
    let k = if d == 1 { 1000 } else { 600u64.div_ceil(n).max(1) };
    if n * k <= i32::MAX as u64 { ((n * k) as u32, (d * k) as u32) } else { (n as u32, d as u32) }
}
fn video_entry(s: &WriterSettings, brand: Brand, atoms: &[(String, Vec<u8>)]) -> Vec<u8> {
    let cc = encoder::codec_type(s.codec).to_be_bytes();
    let prores = s.codec.is_prores();
    let (name, quality): (&str, (u32, u32)) = match (brand, prores) {
        (Brand::Mp4, _) => ("", (0, 0)),
        (_, true) => (
            match s.codec {
                VideoCodec::Prores422Proxy => "Apple ProRes 422 Proxy",
                VideoCodec::Prores422Lt => "Apple ProRes 422 LT",
                VideoCodec::Prores422 => "Apple ProRes 422",
                VideoCodec::Prores422Hq => "Apple ProRes 422 HQ",
                VideoCodec::Prores4444 => "Apple ProRes 4444",
                _ => "Apple ProRes 4444 XQ",
            },
            (0, 0x3ff),
        ),
        (_, false) if s.codec.is_soft() => (if s.codec.is_av1() { "AV1" } else { "VP9" }, (0, 0x200)),
        (_, false) => (if s.codec == VideoCodec::H264 { "H.264" } else { "HEVC" }, (0x200, 0x200)),
    };
    let mut o = Out::default()
        .zeros(6)
        .u16(1)
        .u16(0)
        .u16(0)
        .u32(0)
        .u32(quality.0)
        .u32(quality.1)
        .u16(s.width as u16)
        .u16(s.height as u16)
        .u32(0x48_0000)
        .u32(0x48_0000)
        .u32(0)
        .u16(1);
    let n = name.len().min(31);
    o = o.u8(n as u8).raw(&name.as_bytes()[..n]).zeros(31 - n).u16(if s.alpha.is_some() { 32 } else { 24 }).u16(0xffff);
    for (k, v) in atoms {
        if let Ok(t) = <[u8; 4]>::try_from(k.as_bytes()) {
            if matches!(&t, b"avcC" | b"hvcC" | b"lhvC" | b"av1C" | b"vpcC" | b"dvcC" | b"dvvC") {
                o = o.raw(bx(&t, v))
            }
        }
    }
    // QuickTime's nclc has no range flag: full-range video uses the ISO form everywhere
    let tags = Out::default().u16(s.primaries).u16(s.transfer).u16(s.matrix);
    o = o.raw(if brand == Brand::Mov && (prores || !s.full_range) && !s.codec.is_soft() {
        bx(b"colr", [b"nclc".as_slice(), &tags.0].concat())
    } else {
        bx(b"colr", [b"nclx".as_slice(), &tags.0, &[if s.full_range && !prores { 0x80 } else { 0 }]].concat())
    });
    if !s.codec.is_soft() {
        o = o.raw(bx(b"fiel", [1, 0]));
    }
    if s.par.0 != s.par.1 {
        o = o.raw(bx(b"pasp", Out::default().u32(s.par.0).u32(s.par.1).0));
    }
    if s.sphere || s.half {
        o = o.raw(pn_demux::around::equirect(s.half, s.layout))
    }
    if let Some(e) = &s.eyes {
        o = o.raw(pn_demux::around::eyes(e))
    }
    if s.transfer == 16 {
        if let Some(m) = encoder::mastering(s) {
            // the ISO box stores the primaries in G, B, R order like the SEI
            o = o.raw(bx(b"mdcv", m))
        }
        if let Some(c) = encoder::light_level(s) {
            o = o.raw(bx(b"clli", c))
        }
    }
    if s.dynamic.iter().flat_map(|r| &r.payloads).any(|p| pn_model::dynamic_hdr::Kind::of(p) == Some(pn_model::dynamic_hdr::Kind::Vivid)) {
        o = o.raw(cuvv(&s.dynamic))
    }
    bx(&cc, o.0)
}
/// The box of a track of HDR Vivid (T/UWA 005.2-1-2022 7, Table 6): a bit for every version that its pictures carry, the provider, the highest version.
fn cuvv(runs: &[pn_model::dynamic_hdr::Run]) -> Vec<u8> {
    let versions = runs.iter().flat_map(|r| &r.payloads).filter(|p| pn_model::dynamic_hdr::Kind::of(p) == Some(pn_model::dynamic_hdr::Kind::Vivid)).map(|p| u16::from_be_bytes([p[3], p[4]]));
    let map = versions.fold(0u16, |m, c| m | 1 << (c - 5));
    bx(b"cuvv", Out::default().u16(map).u16(4).u16(5 + 15 - map.leading_zeros() as u16).zeros(16).0)
}
/// The coded picture with the closed captions of its frame, and with the dynamic metadata of it in front (HEVC; the encoder writes lengths of 4 bytes).
fn with_dynamic<R>(s: &WriterSettings, frame: i64, d: &[u8], f: impl FnOnce(&[u8]) -> R) -> Result<R> {
    let said = super::closed::in_picture(s, frame, d)?;
    let d = said.as_deref().unwrap_or(d);
    let p = pn_model::dynamic_hdr::at(&s.dynamic, frame);
    if p.is_empty() || !matches!(s.codec, VideoCodec::Hevc | VideoCodec::Hevc10 | VideoCodec::Hevc42210) {
        return Ok(f(d));
    }
    Ok(f(&pn_model::dynamic_hdr::into_access_unit(d, 4, p)?))
}
fn timecode_entry(s: &WriterSettings) -> Vec<u8> {
    let flags = 2 | u32::from(s.drop_frame);
    bx(
        b"tmcd",
        Out::default()
            .zeros(6)
            .u16(1)
            .u32(0)
            .u32(flags)
            .u32(s.rate.num as u32)
            .u32(s.rate.den as u32)
            .u8(s.rate.nominal().min(255) as u8)
            .u8(0)
            .0,
    )
}
/// What may be replaced when the movie is complete.
pub fn taken(s: &WriterSettings) -> Taken {
    match (s.replace, s.only) {
        (false, _) => Taken::Number,
        (true, None) => Taken::Replace,
        (true, Some(was)) => Taken::Only(was),
    }
}
pub fn create(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    let ext = file_ext(&path.to_string_lossy());
    let brand = match ext.as_str() {
        "mov" | "qt" => Brand::Mov,
        "mp4" | "m4v" => Brand::Mp4,
        "webm" | "mkv" | "m3u8" if !s.codec.is_vc3() && !s.codec.is_j2k() => return super::package::create(path, s),
        "mxf" => return super::mxf::create(path, s),
        "dcp" => return super::dcp::create(path, s),
        "imf" => return super::dcp::create_imf(path, s),
        e => bail!("unknown movie extension '.{e}': use .mov, .mp4, .webm, .mkv, .m3u8 or .mxf"),
    };
    if let Some(p) = super::mxf::problem(&ext, s).or_else(|| s.captions.as_ref().and_then(|_| super::closed::problem(&ext, s))) {
        bail!("{p}");
    }
    ensure!(!(brand == Brand::Mp4 && s.codec.is_prores()), "ProRes needs a .mov file");
    ensure!(s.width <= 16384 && s.height <= 16384, "frame size {}x{} is too large", s.width, s.height);
    if s.drop_frame {
        ensure!(s.rate.den == 1001 && s.rate.nominal() % 30 == 0, "drop-frame timecode only exists at 29.97, 59.94 and 119.88 fps")
    }
    let (scale, unit) = timebase(s.rate);
    let mut m = Muxer::create(path, brand, s.faststart, if s.codec.is_prores() { 8 << 20 } else { 256 << 10 }, taken(s))?;
    m.metadata = s.metadata.clone();
    m.credentials = s.credentials.clone().map(pn_demux::credentials::Maker::new).transpose().context("content credentials")?;
    if s.keeps {
        debug_assert!(!matches!(s.audio, AudioCodec::Aac | AudioCodec::Alac | AudioCodec::Opus) && !s.faststart && s.split.is_none() && !s.two_passes);
        m.at_once()?
    }
    m.tracks.push(Track::new(Media::Video { w: s.width, h: s.height }, scale, unit));
    m.tracks[0].par = s.par;
    if s.sphere {
        m.tracks[0].around = pn_demux::around::equirect_uuid()
    }
    if s.codec.is_prores() && s.alpha == Some(true) {
        // ProRes does not say it, HEVC does: alpha premultiplied with black
        m.tracks[0].graphics = 0x102;
    }
    ensure!(s.alpha.is_none() || matches!(s.codec, VideoCodec::Prores4444 | VideoCodec::Prores4444Xq | VideoCodec::Hevc), "{:?} has no alpha channel: use ProRes 4444 or HEVC 8 bit", s.codec);
    m.chapters = s.chapters.clone();
    m.cover = s.cover.clone();
    let mut audio = vec![];
    for k in 0..s.streams.len().max(1) {
        let channels = s.streams.get(k).map_or(0, |l| l.channels);
        let own = WriterSettings { audio_channels: if channels > 0 { channels } else { s.audio_channels }, ..s.clone() };
        let Some(a) = audio_enc::Encoder::new(&own)? else { break };
        let mut t = Track::new(Media::Audio, s.audio_rate, 1);
        if let Some(l) = s.streams.get(k) {
            (t.name, t.language) = (l.name.clone(), l.language.clone());
        }
        t.alternate = k > 0;
        t.entry = audio_enc::entry(&own, &a, brand, s.streams.get(k).filter(|l| l.channels > 0).map(|l| l.layout));
        match &a {
            audio_enc::Encoder::Pcm { bits, .. } => t.fixed = Some(bits / 8 * own.audio_channels),
            audio_enc::Encoder::Conv(c) => {
                t.unit = c.frames_per_packet;
                t.roll = s.audio == AudioCodec::Aac
            }
            audio_enc::Encoder::Opus(_) => t.unit = audio_enc::OPUS_FRAMES,
        }
        m.tracks.push(t);
        audio.push(Stream { enc: a, pending: vec![], channels: own.audio_channels.max(1) as usize });
    }
    let (tx, rx) = crossbeam_channel::bounded(256);
    let reorder = !s.codec.is_prores() && !s.all_intra;
    let many = s.split.map_or(1, |x| x.lanes.max(1) as usize);
    // (an encoder of the processor has its own queue, and waits with the next picture where that is full)
    let limit = if s.codec.is_soft() { usize::MAX / 2 } else if s.constant && s.bitrate > 0 && !s.multi_pass && !s.two_passes { super::held::INSIDE * many } else if reorder { 16 * many } else { 8 * many };
    let sh = Arc::new(Shared { st: Mutex::new(Flow { limit, ..Default::default() }), cv: Condvar::new(), tx });
    let make: Make = {
        let (sh, s) = (sh.clone(), s.clone());
        match s.codec.is_soft() {
            true => Box::new(move |_| Ok(Box::new(super::soft_enc::Soft::new(&s, sh.clone())?))),
            false => Box::new(move |_| Ok(Box::new(Encoder::new(&s, sh.clone())?))),
        }
    };
    ensure!(!s.codec.is_soft() || !s.two_passes && s.split.is_none() && brand == Brand::Mp4, "AV1 and VP9 have one encoder and one pass, in MP4, WebM or MKV");
    ensure!(!s.two_passes || s.split.is_none(), "two passes are of one encoder");
    let mut enc = Lanes { split: s.split, make, open: vec![] };
    // what cannot be encoded is told before anything is rendered
    if !s.copies {
        let first = enc.of(0)?;
        if s.two_passes {
            first.1.begin_pass(false)?
        }
    }
    Ok(Box::new(Writer::new(s, m, rx, sh, enc, audio, brand, (scale, unit))))
}
impl Writer {
    #[allow(clippy::too_many_arguments)]
    fn new(s: &WriterSettings, m: Muxer, rx: Receiver<Msg>, sh: Arc<Shared>, enc: Lanes, audio: Vec<Stream>, brand: Brand, (scale, unit): (u32, u32)) -> Writer {
        let mux = {
            let (sh, s) = (sh.clone(), s.clone());
            let (done, result) = crossbeam_channel::bounded(1);
            let th = sys::spawn("pn.media.mux", Qos::UserInitiated, move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mux_thread(m, rx, &sh, &s, brand)))
                    .unwrap_or_else(|_| Err(anyhow!("internal error while writing the movie")));
                if let Err(e) = &r {
                    sh.fail_with(e)
                }
                let _ = done.send(r);
            });
            (th, result)
        };
        let chunk = ((s.audio_rate as f64 * AUDIO_CHUNK) as usize).max(1);
        Writer {
            enc: Some(enc),
            audio,
            sh,
            mux: Some(mux),
            scale: scale as i64,
            unit: unit as i64,
            chunk,
            most: IN_FLIGHT * s.split.map_or(1, |x| x.lanes.max(1) as usize),
            pass: s.two_passes as u8,
        }
    }
}
impl Writer {
    /// A picture, or both of a frame of two eyes.
    fn append(&mut self, n: i64, pb: PixelBuffer, other: Option<PixelBuffer>) -> Result<()> {
        self.admit()?;
        let (unit, scale) = (self.unit, self.scale);
        let mut add = || -> Result<()> {
            let e = self.enc.as_mut().context("writer is closed")?;
            // every encoder has a clock of its own; the place in the movie is by the number of the frame
            let at = e.split.map_or(n, |s| s.local(n));
            let lane = e.of(n)?;
            ensure!(n > lane.2, "frames must be appended in order: {n} after {}", lane.2);
            lane.2 = n;
            match &other {
                None => lane.1.encode(n, &pb, at * unit, unit, scale),
                Some(right) => lane.1.encode_eyes(n, &pb, right, at * unit, unit, scale),
            }
        };
        let r = add();
        if r.is_err() {
            self.sh.st.lock().inflight -= 1
        }
        r
    }
}
impl MovieWriter for Writer {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        self.enc.as_ref().context("writer is closed")?.open.first().context("writer is closed")?.1.pixel_buffer()
    }
    fn pixel_buffer_of(&mut self, n: i64) -> Result<NewPixelBuffer> {
        self.enc.as_mut().context("writer is closed")?.of(n)?.1.pixel_buffer()
    }
    fn append_video(&mut self, n: i64, pb: PixelBuffer) -> Result<()> {
        self.append(n, pb, None)
    }
    fn append_eyes(&mut self, n: i64, left: PixelBuffer, right: PixelBuffer) -> Result<()> {
        self.append(n, left, Some(right))
    }
    fn append_packet(&mut self, p: super::through::Packet) -> Result<()> {
        self.admit()?;
        self.send(Msg::Video(Unit::Copied(p)))
    }
    fn rest(&mut self) -> Result<()> {
        self.sh.check()?;
        self.enc.iter().flat_map(|e| &e.open).try_for_each(|l| l.1.rest())
    }
    fn next_pass(&mut self) -> Result<Option<Vec<(i64, i64)>>> {
        self.sh.check()?;
        if !(1..=2).contains(&self.pass) {
            return Ok(None);
        }
        let last = self.pass == 2;
        let lane = self.enc.as_mut().and_then(|e| e.open.first_mut()).context("writer is closed")?;
        // everything it has comes out, then it looks at it
        lane.1.complete()?;
        let again = lane.1.end_pass(last, self.unit, self.scale)?;
        if last || again.is_empty() {
            self.pass = 3;
            self.send(Msg::Pass(None))?;
            return Ok(None);
        }
        lane.1.begin_pass(true)?;
        lane.2 = i64::MIN;
        self.pass = 2;
        self.send(Msg::Pass(Some(again.clone())))?;
        Ok(Some(again))
    }
    fn append_stream(&mut self, stream: usize, samples: &[f32]) -> Result<()> {
        self.sh.check()?;
        ensure!(stream < self.audio.len(), "this movie has {} audio tracks", self.audio.len());
        let channels = self.audio[stream].channels;
        ensure!(samples.len().is_multiple_of(channels), "audio must be whole frames of {channels} channels");
        self.audio[stream].pending.extend_from_slice(samples);
        while self.audio[stream].pending.len() >= self.chunk * channels {
            let a = &mut self.audio[stream];
            let rest = a.pending.split_off(self.chunk * channels);
            let part = std::mem::replace(&mut a.pending, rest);
            self.send_audio(stream, &part)?
        }
        Ok(())
    }
    fn set_light(&mut self, max_cll: f32, max_fall: f32) -> Result<()> {
        self.send(Msg::Light(encoder::light_bytes(max_cll, max_fall)))
    }
    fn finish_named(mut self: Box<Self>) -> Result<(u64, PathBuf)> {
        self.finish_inner()
    }
    fn finish_kept(mut self: Box<Self>) -> Result<(PathBuf, Option<AnyError>)> {
        let mut r = self.finish_inner();
        if let (Err(_), Some((th, result))) = (&r, self.mux.take()) {
            // no picture comes any more: what is there is ended as it is
            self.enc = None;
            let _ = self.sh.tx.send(Msg::Finish(vec![]));
            let _ = th.join();
            r = result.recv().unwrap_or_else(|_| Err(anyhow!("internal error while writing the movie")))
        }
        Ok((r?.1, self.sh.check().err()))
    }
    fn cancel(self: Box<Self>) {
        // dropping removes the unfinished file
    }
}
impl Writer {
    /// Wait until fewer than the allowed number of frames are in flight. Encoders that look ahead hold frames back: when nothing has come
    /// out for a while although the encoder could be waiting for input, the limit grows.
    fn admit(&self) -> Result<()> {
        let mut g = self.sh.st.lock();
        let (mut seen, mut grown) = ((g.written, Instant::now()), Instant::now());
        loop {
            g.check()?;
            if g.inflight < g.limit {
                g.inflight += 1;
                return Ok(());
            }
            if g.written != seen.0 {
                (seen, grown) = ((g.written, Instant::now()), Instant::now())
            }
            ensure!(seen.1.elapsed() < SILENCE, "the video encoder stopped responding");
            if g.limit < self.most && grown.elapsed() > Duration::from_millis(400) {
                g.limit += 8;
                grown = Instant::now();
                logd!("media", "encoder holds back frames: in-flight limit is now {}", g.limit);
                continue;
            }
            self.sh.cv.wait_for(&mut g, Duration::from_millis(50));
        }
    }
    fn send_audio(&mut self, stream: usize, x: &[f32]) -> Result<()> {
        let b = self.audio[stream].enc.push(x)?;
        self.send(Msg::Audio(stream, b))
    }
    fn send(&self, m: Msg) -> Result<()> {
        if self.sh.tx.send(m).is_err() {
            self.sh.check()?;
            bail!("the movie writer stopped")
        }
        Ok(())
    }
    fn finish_inner(&mut self) -> Result<(u64, PathBuf)> {
        self.sh.check()?;
        let mut summary = vec![];
        for k in 0..self.audio.len() {
            let rest = std::mem::take(&mut self.audio[k].pending);
            if !rest.is_empty() {
                self.send_audio(k, &rest)?
            }
            let (b, s) = self.audio[k].enc.finish()?;
            self.send(Msg::Audio(k, b))?;
            summary.push(s)
        }
        // deliver every frame, then close the encoder so that nothing can arrive after Finish
        self.enc.as_mut().context("writer is closed")?.complete()?;
        self.enc = None;
        self.sh.check()?;
        self.send(Msg::Finish(summary))?;
        let (th, result) = self.mux.take().context("writer is closed")?;
        let _ = th.join();
        result.recv().unwrap_or_else(|_| Err(anyhow!("internal error while writing the movie")))
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        // no more callbacks, then stop the muxer (its temporary file disappears with it)
        self.enc = None;
        if let Some((th, _)) = self.mux.take() {
            self.sh.fail("cancelled".into());
            let _ = self.sh.tx.send(Msg::Cancel);
            let _ = th.join();
        }
    }
}

// ------------------------------------------------------------------ muxer thread
struct Pending {
    stream: usize,
    time: f64,
    block: Block,
    bytes: usize,
}
fn mux_thread(mut m: Muxer, rx: Receiver<Msg>, sh: &Shared, s: &WriterSettings, brand: Brand) -> Result<(u64, PathBuf)> {
    let (tracks, mut over) = (m.tracks.len(), false);
    let mut r = match written(&mut m, &rx, sh, s, brand, &mut over) {
        Ok(Some(light)) => closed(&mut m, s, light),
        Ok(None) => bail!("cancelled"),
        // (who has said that it ends waits for this thread, and says nothing more)
        Err(e) if s.keeps && !over => {
            // who appends hears of it, and says whether what is there is wanted
            sh.fail_with(&e);
            loop {
                match rx.recv() {
                    Ok(Msg::Finish(_)) => break Err(e),
                    Ok(Msg::Cancel) | Err(_) => return Err(e),
                    Ok(_) => {}
                }
            }
        }
        Err(e) => Err(e),
    };
    for room in [false, true] {
        if let (true, Err(e)) = (s.keeps, &r) {
            sh.fail_with(e);
            r = m.keep(tracks, room).and_then(|_| closed(&mut m, s, None))
        }
    }
    m.named(r?)
}
/// Everything that comes, until it ends (`over`); the light of it, where it was measured. None: nothing of it is wanted.
fn written(m: &mut Muxer, rx: &Receiver<Msg>, sh: &Shared, s: &WriterSettings, brand: Brand, over: &mut bool) -> Result<Option<Option<[u8; 4]>>> {
    let (_, unit) = timebase(s.rate);
    let scale = m.tracks[0].timescale as f64;
    let mut video = 0f64;
    let streams = m.tracks.len().saturating_sub(1).max(1);
    let mut audio_time = vec![0f64; streams];
    let mut queue: VecDeque<Pending> = VecDeque::new();
    let mut waiting = 0usize;
    let mut packets = vec![0i64; streams];
    let hdr = !s.codec.is_prores() && encoder::light_level(s).is_some() && s.transfer == 16;
    let mut light = None;
    let mut stitch = s.split.map(|x| Stitch::new(x.segment));
    let mut first_of = -1;
    let mut said: Option<super::through::Atoms> = None;
    let mut kept = if s.two_passes { Some(Kept::new(m.path())?) } else { None };
    let frame_bytes = match s.audio {
        AudioCodec::Pcm16 => 2,
        AudioCodec::Pcm24 => 3,
        _ => 4,
    } * s.audio_channels.max(1) as usize;
    let per_packet = m.tracks.get(1).map_or(1, |t| t.unit) as i64;
    let mut flush = |m: &mut Muxer, queue: &mut VecDeque<Pending>, waiting: &mut usize, until: f64| -> Result<()> {
        while queue.front().is_some_and(|p| p.time <= until || *waiting > AUDIO_PENDING) {
            let p = queue.pop_front().unwrap();
            *waiting -= p.bytes;
            match p.block {
                Block::Pcm(b) => m.frames(1 + p.stream, &b)?,
                Block::Packets(v) => {
                    for d in v {
                        m.sample(1 + p.stream, &d, packets[p.stream] * per_packet, true)?;
                        packets[p.stream] += 1
                    }
                }
            }
        }
        Ok(())
    };
    while let Ok(msg) = rx.recv() {
        match msg {
            // of two passes: what comes waits until both are over
            Msg::Video(e) if kept.is_some() => {
                {
                    let mut g = sh.st.lock();
                    g.inflight = g.inflight.saturating_sub(1);
                    g.written += 1;
                }
                if let Some(k) = &mut kept {
                    e.with_bytes(|d| k.add(e.frame(), e.sync(), || e.atoms(), d))??;
                }
                sh.cv.notify_all();
            }
            Msg::Pass(next) => {
                let k = kept.as_mut().context("one pass")?;
                match next {
                    Some(r) => k.next_pass(r),
                    None => {
                        k.close();
                        if k.left > 0 {
                            logw!("media", "{} parts of the second pass did not fit in their places: they stay as the first one made them", k.left)
                        }
                    }
                }
            }
            Msg::Video(e) => {
                // it is out of its encoder, whenever it is written
                {
                    let mut g = sh.st.lock();
                    g.inflight = g.inflight.saturating_sub(1);
                    g.written += 1;
                }
                let ready = match &mut stitch {
                    None => vec![e],
                    Some(x) => x.take(e.frame(), e),
                };
                for e in ready {
                    // every encoder may say its own configuration
                    let segment = s.split.map_or(0, |x| x.segment_of(e.frame()));
                    let other = match &e {
                        Unit::Copied(p) => said.as_ref().is_none_or(|a| !Arc::ptr_eq(a, &p.atoms) && **a != *p.atoms),
                        _ => false,
                    };
                    if let Unit::Copied(p) = &e {
                        said = Some(p.atoms.clone());
                    }
                    if segment != first_of || other {
                        first_of = segment;
                        let entry = video_entry(s, brand, &e.atoms());
                        m.describe(0, entry);
                    }
                    let pts = e.frame() * unit as i64;
                    let t = pts as f64 / scale;
                    flush(m, &mut queue, &mut waiting, t)?;
                    e.with_bytes(|d| {
                        with_dynamic(s, e.frame(), d, |d| {
                            if hdr && s.codec.is_av1() {
                                m.light_in_next(&encoder::light_places_av1(d));
                            } else if hdr && e.sync() && !matches!(e, Unit::Copied(_)) {
                                m.light_in_next(&encoder::light_places(d));
                            }
                            m.sample(0, d, pts, e.sync())
                        })
                    })???;
                    video = video.max(t);
                }
                sh.cv.notify_all();
            }
            Msg::Light(v) => light = Some(v),
            Msg::Audio(k, b) => {
                let (bytes, secs) = match &b {
                    Block::Pcm(v) => (v.len(), (v.len() / frame_bytes) as f64 / s.audio_rate as f64),
                    Block::Packets(v) => (v.iter().map(Vec::len).sum(), v.len() as f64 * per_packet as f64 / s.audio_rate as f64),
                };
                if bytes > 0 {
                    queue.push_back(Pending { stream: k, time: audio_time[k], block: b, bytes });
                    waiting += bytes;
                    audio_time[k] += secs;
                }
                // what two passes left is written as far as there is sound
                if let Some(k) = &mut kept {
                    let until = audio_time.iter().copied().fold(f64::INFINITY, f64::min);
                    video = video.max(write_kept(k, m, s, brand, hdr, unit as i64, until, &mut |m, t| flush(m, &mut queue, &mut waiting, t))?);
                }
                // audio that is behind the picture is written at once
                flush(m, &mut queue, &mut waiting, video)?
            }
            Msg::Finish(summary) => {
                *over = true;
                if sh.st.lock().error.is_some() && !s.keeps {
                    bail!("cancelled")
                }
                if let Some(k) = &mut kept {
                    ensure!(k.closed(), "a pass of the encoder is not over");
                    write_kept(k, m, s, brand, hdr, unit as i64, f64::INFINITY, &mut |m, t| flush(m, &mut queue, &mut waiting, t))?;
                }
                flush(m, &mut queue, &mut waiting, f64::INFINITY)?;
                if matches!(s.audio, AudioCodec::Aac | AudioCodec::Alac | AudioCodec::Opus) {
                    for (k, x) in summary.iter().enumerate() {
                        m.tracks[1 + k].edit = Some((x.leading as i64, x.frames))
                    }
                }
                if let Some(x) = stitch.take().filter(|_| m.progress(0).0 > 0) {
                    let frames = sh.st.lock().written as i64;
                    x.end(frames).map_err(|e| anyhow!(e))?;
                }
                return Ok(Some(light));
            }
            Msg::Cancel => break,
        }
    }
    Ok(None)
}
/// What stands behind the pictures, and the header. Its size.
fn closed(m: &mut Muxer, s: &WriterSettings, light: Option<[u8; 4]>) -> Result<u64> {
    let (_, unit) = timebase(s.rate);
    let (n, last) = m.progress(0);
    ensure!(n > 0, "no video frames were written");
    if let Some(tc) = s.start_timecode {
        // one sample covering the whole movie
        let mut t = Track::new(Media::Timecode, m.tracks[0].timescale, (last + unit as i64).min(u32::MAX as i64) as u32);
        t.entry = timecode_entry(s);
        m.tracks.push(t);
        let k = m.tracks.len() - 1;
        m.sample(k, &(tc as i32).to_be_bytes(), 0, true)?
    }
    let length = Time::from_scale(last + unit as i64, m.tracks[0].timescale as i64);
    super::text::add(m, &s.subtitles, length, s.webvtt)?;
    super::closed::add(m, s)?;
    super::still::add(m, s)?;
    if let Some(v) = light {
        m.set_light(v)?
    }
    m.write_chapters(last + unit as i64)?;
    m.close()
}

/// Writes what two passes left, up to a time; `before` every frame comes the sound that is due. The time of the last frame that was written.
#[allow(clippy::too_many_arguments)]
fn write_kept(k: &mut Kept, m: &mut Muxer, s: &WriterSettings, brand: Brand, hdr: bool, unit: i64, until: f64, before: &mut dyn FnMut(&mut Muxer, f64) -> Result<()>) -> Result<f64> {
    let scale = m.tracks[0].timescale as f64;
    let mut at = 0f64;
    while k.peek().is_some_and(|u| (u.frame * unit) as f64 / scale <= until) {
        let Some((u, d, atoms)) = k.take()? else { break };
        let pts = u.frame * unit;
        let t = pts as f64 / scale;
        if u.sync || m.progress(0).0 == 0 {
            m.describe(0, video_entry(s, brand, atoms));
        }
        before(m, t)?;
        with_dynamic(s, u.frame, &d, |d| {
            if hdr && u.sync {
                m.light_in_next(&encoder::light_places(d));
            }
            m.sample(0, d, pts, u.sync)
        })??;
        at = at.max(t);
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Clone)]
    pub struct Made {
        pub frame: i64,
        pub sync: bool,
        pub data: Vec<u8>,
        pub atoms: Vec<(String, Vec<u8>)>,
    }
    /// An encoder that gives what another program has made, some frames later and in its own time.
    struct Fake {
        units: Vec<Made>,
        got: Mutex<Vec<i64>>,
        to: Mutex<Option<std::thread::JoinHandle<()>>>,
        tx: Sender<Option<Made>>,
        sent: Mutex<usize>,
    }
    impl Fake {
        fn new(sh: Arc<Shared>, units: Vec<Made>, slow: u64) -> Fake {
            let (tx, rx) = crossbeam_channel::unbounded::<Option<Made>>();
            let th = std::thread::spawn(move || {
                let mut n = slow * 7 + 1;
                while let Ok(Some(u)) = rx.recv() {
                    n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(11);
                    std::thread::sleep(Duration::from_micros((n >> 40) % (300 * (slow + 1))));
                    let _ = sh.tx.send(Msg::Video(Unit::Made(u)));
                }
            });
            Fake { units, got: Mutex::default(), to: Mutex::new(Some(th)), tx, sent: Mutex::new(0) }
        }
        fn give(&self, upto: usize) {
            let mut s = self.sent.lock();
            while *s < upto.min(self.units.len()) {
                let _ = self.tx.send(Some(self.units[*s].clone()));
                *s += 1;
            }
        }
    }
    impl Machine for Fake {
        fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
            PixelBuffer::new(16, 16, pn_gpu::fourcc(b"420v"))
        }
        fn encode(&self, frame: i64, _: &PixelBuffer, _: i64, _: i64, _: i64) -> Result<()> {
            let mut g = self.got.lock();
            g.push(frame);
            let n = g.len();
            drop(g);
            // (three are held back, as an encoder with B-frames does)
            self.give(n.saturating_sub(3));
            Ok(())
        }
        fn complete(&self) -> Result<()> {
            self.give(self.got.lock().len());
            let _ = self.tx.send(None);
            if let Some(t) = self.to.lock().take() {
                let _ = t.join();
            }
            Ok(())
        }
    }
    fn ffmpeg(args: &[&str]) -> Option<Vec<u8>> {
        std::process::Command::new("ffmpeg").args(args).output().ok().filter(|o| o.status.success()).map(|o| o.stdout)
    }
    fn pictures(f: &Path) -> Vec<String> {
        let o = ffmpeg(&["-v", "error", "-xerror", "-i", f.to_str().unwrap(), "-map", "0:v", "-f", "framemd5", "-"]).unwrap_or_else(|| panic!("{} cannot be decoded", f.display()));
        String::from_utf8_lossy(&o).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect()
    }
    /// A recording that something ends (the disk is full, also for its header alone; the encoder gives up) is a movie of what was written, and says what it was. Cancelled
    /// nothing is left.
    #[test]
    fn a_recording_that_breaks_is_a_movie() {
        let dir = std::env::temp_dir().join(format!("pn-writer-keeps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("all.mp4");
        if ffmpeg(&["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=200", "-c:v", "libx264", "-preset", "ultrafast", "-bf", "2", "-g", "25", "-pix_fmt", "yuv420p", "-threads", "4", src.to_str().unwrap()]).is_none() {
            return pn_base::skips::missing("ffmpeg");
        }
        let all = pictures(&src);
        let c = pn_demux::open(&src).unwrap();
        let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
        let first = t.samples.iter().map(|s| s.pts).min().unwrap();
        let units: Vec<Made> = t.samples.iter().map(|s| Made { frame: (s.pts - first) / s.dur as i64, sync: s.sync, data: c.read_sample(t, s).unwrap(), atoms: t.atoms.clone() }).collect();
        let total: u64 = units.iter().map(|u| u.data.len() as u64).sum();
        let s = WriterSettings { codec: VideoCodec::H264, width: 320, height: 180, rate: FrameRate::new(25, 1), primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::None, faststart: false, start_timecode: Some(90_000), keeps: true, ..Default::default() };
        // a hang is red
        fn within<R: Send + 'static>(what: &str, f: impl FnOnce() -> R + Send + 'static) -> R {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(f()));
            rx.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| panic!("{what}: it does not end"))
        }
        // (bytes that the disk takes, the encoder gives up, cancelled; at least so many pictures)
        let mut cases = vec![("whole", None, false, false, 200), ("half", Some(total / 2), false, false, 60), ("its header", Some(total + 60), false, false, 150), ("encoder", None, true, false, 90), ("cancelled", Some(total / 2), false, true, 0)];
        // (behind each of the pictures of a group: they come in another order than they are shown in)
        let end = |n: usize| units[..n].iter().map(|u| u.data.len() as u64).sum::<u64>();
        cases.extend([("a", 101), ("b", 102), ("c", 103), ("d", 104)].map(|(what, n)| (what, Some(end(n) + units[n].data.len() as u64 - 1), false, false, 60)));
        for (what, full, gives_up, cancelled, least) in cases {
            let d = dir.join(what);
            std::fs::create_dir_all(&d).unwrap();
            pn_base::output::simulate_full(&d, full);
            let mut m = Muxer::create(&d.join("a.mov"), Brand::Mov, false, 0, Taken::Number).unwrap();
            m.at_once().unwrap();
            let (scale, unit) = timebase(s.rate);
            m.tracks.push(Track::new(Media::Video { w: 320, h: 180 }, scale, unit));
            let (tx, rx) = crossbeam_channel::bounded(256);
            let sh = Arc::new(Shared { st: Mutex::new(Flow { limit: 16, ..Default::default() }), cv: Condvar::new(), tx });
            let (sh2, u) = (sh.clone(), units.clone());
            let lanes = Lanes { split: None, make: Box::new(move |_| Ok(Box::new(Fake::new(sh2.clone(), u.clone(), 0)))), open: vec![] };
            let mut w = Box::new(Writer::new(&s, m, rx, sh.clone(), lanes, vec![], Brand::Mov, (scale, unit)));
            let mut r = Ok(());
            for n in 0..200 {
                if n == 100 && gives_up {
                    std::thread::sleep(Duration::from_millis(100));
                    sh.fail("the encoder gave up".into())
                }
                r = w.append_video(n, PixelBuffer::new(16, 16, pn_gpu::fourcc(b"420v")).unwrap().freeze());
                if r.is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_micros(300));
            }
            if full.is_some() {
                // whoever still gives something is not held up by a thread that writes nothing any more
                let tx = sh.tx.clone();
                within(what, move || (0..600).for_each(|_| _ = tx.send(Msg::Light([0; 4]))))
            }
            if cancelled {
                within(what, move || (w as Box<dyn MovieWriter>).cancel());
                assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "{what}: something is left");
                continue;
            }
            let (at, why) = within(what, move || w.finish_kept()).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            assert_eq!(why.is_some(), full.is_some() || gives_up, "{what}: {why:?}");
            assert!(r.is_ok() || why.is_some(), "{what}");
            let is = pictures(&at);
            println!("{what}: {} pictures, {why:?}", is.len());
            assert!(is.len() >= least && is[..] == all[..is.len()], "{what}: {} pictures", is.len());
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "{what}");
            pn_base::output::simulate_full(&d, None);
        }
        // the disk is full with the last of the sound, which waits for pictures until it is said that none come any more: nobody says anything after that
        let s = WriterSettings { audio: AudioCodec::Pcm16, audio_rate: 48_000, audio_channels: 2, ..s };
        let (secs, bytes) = (8, 48_000 * 4u64);
        for (what, room) in [("sound", total + (secs + 2) * bytes), ("sound and header", total + secs * bytes + 100)] {
            let d = dir.join(what);
            std::fs::create_dir_all(&d).unwrap();
            pn_base::output::simulate_full(&d, Some(room));
            let mut m = Muxer::create(&d.join("a.mov"), Brand::Mov, false, 0, Taken::Number).unwrap();
            m.at_once().unwrap();
            let (scale, unit) = timebase(s.rate);
            m.tracks.push(Track::new(Media::Video { w: 320, h: 180 }, scale, unit));
            let a = audio_enc::Encoder::new(&s).unwrap().unwrap();
            let mut t = Track::new(Media::Audio, 48_000, 1);
            (t.entry, t.fixed) = (audio_enc::entry(&s, &a, Brand::Mov, None), Some(4));
            m.tracks.push(t);
            let (tx, rx) = crossbeam_channel::bounded(256);
            let sh = Arc::new(Shared { st: Mutex::new(Flow { limit: 16, ..Default::default() }), cv: Condvar::new(), tx });
            let (sh2, u) = (sh.clone(), units.clone());
            let lanes = Lanes { split: None, make: Box::new(move |_| Ok(Box::new(Fake::new(sh2.clone(), u.clone(), 0)))), open: vec![] };
            let mut w = Box::new(Writer::new(&s, m, rx, sh.clone(), lanes, vec![Stream { enc: a, pending: vec![], channels: 2 }], Brand::Mov, (scale, unit)));
            for n in 0..200 {
                w.append_video(n, PixelBuffer::new(16, 16, pn_gpu::fourcc(b"420v")).unwrap().freeze()).unwrap_or_else(|e| panic!("{what}: {n}: {e:#}"))
            }
            // (four seconds more than there are pictures)
            (0..secs + 4).for_each(|_| w.append_audio(&[0.25; 96_000]).unwrap());
            let (at, why) = within(what, move || w.finish_kept()).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            let why = format!("{:#}", why.expect("it says that the disk is full"));
            assert!(why.contains("disk full"), "{what}: {why}");
            let heard = ffmpeg(&["-v", "error", "-xerror", "-i", at.to_str().unwrap(), "-map", "0:a", "-f", "s16le", "-"]).expect("its sound can be read");
            let is = pictures(&at);
            println!("{what}: {} pictures, {} s of sound, {why}", is.len(), heard.len() as f64 / bytes as f64);
            assert!(is.len() >= 190 && is[..] == all[..is.len()] && heard.len() as u64 >= (secs - 1) * bytes && heard.chunks(2).all(|v| v == &heard[..2]), "{what}: {} pictures, {} bytes of sound", is.len(), heard.len());
            pn_base::output::simulate_full(&d, None);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Segments that another program encoded, each by itself, put together by the writer as it would do with several encoders: the file is one stream,
    /// every picture is there once and in its place, with the sound; also where encoders say different configurations.
    #[test]
    fn segments_become_one_movie() {
        let dir = std::env::temp_dir().join(format!("pn-writer-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let total = 230i64;
        // (name, encoder of every segment, split)
        let x264 = |more: &str| format!("-c:v libx264 -preset ultrafast -bf 2 -g 500 -sc_threshold 0 -pix_fmt yuv420p {more}");
        let cases: Vec<(&str, VideoCodec, Split, Vec<String>)> = vec![
            ("same.mp4", VideoCodec::H264, Split { segment: 50, lanes: 2, alone: false }, vec![x264("")]),
            ("three.mp4", VideoCodec::H264, Split { segment: 25, lanes: 3, alone: false }, vec![x264("")]),
            ("other.mp4", VideoCodec::H264, Split { segment: 50, lanes: 2, alone: false }, vec![x264(""), x264("-coder 0 -refs 1 -level 5.1")]),
            ("hevc.mov", VideoCodec::Hevc, Split { segment: 60, lanes: 2, alone: false }, vec!["-c:v libx265 -preset ultrafast -x265-params keyint=500:open-gop=0:bframes=2:pools=4:log-level=none -pix_fmt yuv420p -tag:v hvc1".into()]),
            ("intra.mov", VideoCodec::Prores422, Split { segment: 4, lanes: 2, alone: true }, vec!["-c:v prores_ks -profile:v 2 -pix_fmt yuv422p10le".into()]),
        ];
        for (name, codec, split, how) in cases {
            let parts = if split.alone { 1 } else { (total + split.segment - 1) / split.segment };
            let mut units: std::collections::BTreeMap<i64, Vec<Made>> = Default::default();
            let mut want = vec![];
            for k in 0..parts {
                let (a, b) = if split.alone { (0, total) } else { (k * split.segment, ((k + 1) * split.segment).min(total)) };
                let f = dir.join(format!("part{k}-{name}"));
                let filter = format!("trim=start_frame={a}:end_frame={b},setpts=PTS-STARTPTS");
                let mut v = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25", "-vf", &filter, "-threads", "4"];
                v.extend(how[k as usize % how.len()].split_whitespace());
                v.push(f.to_str().unwrap());
                if ffmpeg(&v).is_none() {
                    return pn_base::skips::missing("ffmpeg");
                }
                want.extend(pictures(&f));
                let c = pn_demux::open(&f).unwrap();
                let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
                let first = t.samples.iter().map(|s| s.pts).min().unwrap();
                for s in t.samples.iter() {
                    let frame = a + (s.pts - first) / s.dur as i64;
                    let key = if split.alone { split.lane(frame) as i64 } else { k };
                    units.entry(key).or_default().push(Made { frame, sync: s.sync, data: c.read_sample(t, s).unwrap(), atoms: t.atoms.clone() });
                }
            }
            assert_eq!(want.len() as i64, total, "{name}");
            let s = WriterSettings { codec, width: 320, height: 180, rate: FrameRate::new(25, 1), primaries: 1, transfer: 1, matrix: 1, audio: if name.ends_with("mov") { AudioCodec::Pcm16 } else { AudioCodec::Alac }, audio_rate: 48_000, audio_channels: 2, split: Some(split), start_timecode: Some(90_000), ..Default::default() };
            let f = dir.join(name);
            let brand = if name.ends_with("mov") { Brand::Mov } else { Brand::Mp4 };
            let make = |drop_one: bool| {
                let mut m = Muxer::create(&f, brand, true, 1 << 16, Taken::Replace).unwrap();
                let (scale, unit) = timebase(s.rate);
                m.tracks.push(Track::new(Media::Video { w: 320, h: 180 }, scale, unit));
                let a = audio_enc::Encoder::new(&s).unwrap().unwrap();
                let mut t = Track::new(Media::Audio, 48_000, 1);
                t.entry = audio_enc::entry(&s, &a, brand, None);
                match &a {
                    audio_enc::Encoder::Pcm { bits, .. } => t.fixed = Some(bits / 8 * 2),
                    audio_enc::Encoder::Conv(c) => t.unit = c.frames_per_packet,
                    audio_enc::Encoder::Opus(_) => unreachable!(),
                }
                m.tracks.push(t);
                let (tx, rx) = crossbeam_channel::bounded(256);
                let sh = Arc::new(Shared { st: Mutex::new(Flow { limit: 16 * split.lanes as usize, ..Default::default() }), cv: Condvar::new(), tx });
                let (sh2, units) = (sh.clone(), units.clone());
                let mut gone = drop_one;
                let machines = Lanes {
                    split: Some(split),
                    // (the first ones are the slow ones)
                    make: Box::new(move |key| {
                        let mut u = units[&key].clone();
                        if std::mem::take(&mut gone) {
                            u.remove(3);
                        }
                        Ok(Box::new(Fake::new(sh2.clone(), u, if key % 2 == 0 { 5 } else { 0 })))
                    }),
                    open: vec![],
                };
                Writer::new(&s, m, rx, sh, machines, vec![Stream { enc: a, pending: vec![], channels: 2 }], brand, (scale, unit))
            };
            let mut w = make(false);
            let mut most = 0;
            for (i, n) in split.order(total).into_iter().enumerate() {
                let pb = w.pixel_buffer_of(n).unwrap();
                w.append_video(n, pb.freeze()).unwrap();
                most = most.max(w.enc.as_ref().unwrap().open.len());
                // sound follows what was made
                w.append_stream(0, &[0.1f32; 1920 * 2]).unwrap();
                let _ = i;
            }
            assert_eq!(most, split.lanes as usize, "{name}: encoders at once");
            let (size, at) = Box::new(w).finish_named().unwrap();
            assert_eq!((size, &at), (std::fs::metadata(&f).unwrap().len(), &f));
            // another program: every picture, once, in order, without an error
            assert!(pictures(&f) == want, "{name}: other pictures than were encoded");
            let o = std::process::Command::new("ffprobe").args(["-v", "error", "-select_streams", "v", "-show_entries", "packet=dts,pts,flags", "-of", "csv=p=0"]).arg(&f).output().unwrap();
            let p: Vec<(i64, i64, bool)> = String::from_utf8_lossy(&o.stdout).lines().map(|l| { let mut x = l.split(','); let pts = x.next().unwrap().parse().unwrap(); (pts, x.next().unwrap().parse().unwrap(), x.next().unwrap().starts_with('K')) }).collect();
            assert!(p.windows(2).all(|w| w[0].1 < w[1].1) && p.iter().all(|x| x.0 >= x.1), "{name}: the clock");
            let mut shown: Vec<i64> = p.iter().map(|x| x.0).collect();
            shown.sort();
            assert!(shown.windows(2).all(|w| w[1] - w[0] == shown[1] - shown[0]) && shown.len() as i64 == total, "{name}: the pictures lie evenly");
            let keys = p.iter().filter(|x| x.2).count() as i64;
            assert_eq!(keys, if split.alone { total } else { parts }, "{name}: key frames");
            // ours
            let i = crate::probe(&f).unwrap();
            assert_eq!((i.video[0].frames, i.start_tc, i.audio.len()), (total, Some(90_000), 1), "{name}");
            assert!((i.audio[0].duration.secs() - total as f64 / 25.0).abs() < 0.03, "{name}: {:?}", i.audio[0]);
            // (not while the tests of decoders let those of everybody here keep what they are given)
            let _alone = crate::imp::movie::ALONE.lock();
            let v = crate::open_video(&f, 0, Default::default()).unwrap();
            for n in [0, 49, 50, 51, 99, 100, 120, 149, 150, 199, 229, 24, 25, 59, 60] {
                let x = v.get(n).unwrap_or_else(|e| panic!("{name}: {n}: {e:#}"));
                assert!(x.index == n && !x.concealed, "{name}: {n}");
            }
            let b = std::fs::read(&f).unwrap();
            let at = b.windows(4).position(|w| w == b"stsd").unwrap();
            assert_eq!(u32::from_be_bytes(b[at + 8..at + 12].try_into().unwrap()) as usize, how.len(), "{name}: configurations");
            // a frame that an encoder keeps is an error, and no file
            std::fs::remove_file(&f).unwrap();
            let mut w = make(true);
            let mut r = Ok(());
            for n in split.order(total) {
                let pb = w.pixel_buffer_of(n).unwrap();
                r = r.and(w.append_video(n, pb.freeze()));
            }
            let e = r.map(|_| Box::new(w).finish_named()).and_then(|x| x).unwrap_err();
            assert!(format!("{e:#}").contains("frames"), "{name}: {e:#}");
            assert!(!f.exists(), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// cm-hdr10plus, cm-hdrvivid: the dynamic metadata of every frame is in front of its picture, whatever order the encoder gives them in; the pictures
    /// are those that were encoded, and a track of HDR Vivid says so in its box.
    #[test]
    fn dynamic_metadata_is_in_front_of_every_picture() {
        use pn_model::dynamic_hdr::{Kind, Run, st2094_40, vivid};
        let dir = std::env::temp_dir().join(format!("pn-writer-dynamic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let total = 40i64;
        let src = dir.join("x265.mov");
        let v = ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25", "-frames:v", "40", "-threads", "4", "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=20:bframes=3:log-level=none", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1"];
        if ffmpeg(&[&v[..], &[src.to_str().unwrap()]].concat()).is_none() {
            return pn_base::skips::missing("ffmpeg");
        }
        let want = pictures(&src);
        let c = pn_demux::open(&src).unwrap();
        let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
        let first = t.samples.iter().map(|s| s.pts).min().unwrap();
        let units: Vec<Made> = t.samples.iter().map(|s| Made { frame: (s.pts - first) / s.dur as i64, sync: s.sync, data: c.read_sample(t, s).unwrap(), atoms: t.atoms.clone() }).collect();
        let frame = |peak: u32| st2094_40::Metadata { version: 1, light: vec![st2094_40::Light { maxscl: [peak, peak, peak], average_maxrgb: peak / 4, distribution: vec![(1, 1), (50, peak / 3), (99, peak)], fraction_bright_pixels: 0 }], tone: vec![None], ..Default::default() }.write().unwrap();
        let vivid = vivid::Metadata { oriented: vivid::VERSION_1, system_start_code: 1, maximum_maxrgb_pq: 3000, ..Default::default() }.write().unwrap();
        let runs = vec![Run { from: 0, count: 10, payloads: vec![frame(1000)] }, Run { from: 10, count: 15, payloads: vec![frame(4000), vivid.clone()] }, Run { from: 30, count: 10, payloads: vec![frame(200)] }];
        for (name, runs) in [("dynamic.mov", runs), ("none.mov", vec![])] {
            let s = WriterSettings { codec: VideoCodec::Hevc10, width: 320, height: 180, rate: FrameRate::new(25, 1), primaries: 9, transfer: 16, matrix: 9, audio: AudioCodec::None, dynamic: runs.clone(), ..Default::default() };
            let f = dir.join(name);
            let mut m = Muxer::create(&f, Brand::Mov, true, 1 << 16, Taken::Replace).unwrap();
            let (scale, unit) = timebase(s.rate);
            m.tracks.push(Track::new(Media::Video { w: 320, h: 180 }, scale, unit));
            let (tx, rx) = crossbeam_channel::bounded(256);
            let sh = Arc::new(Shared { st: Mutex::new(Flow { limit: 16, ..Default::default() }), cv: Condvar::new(), tx });
            let (sh2, u) = (sh.clone(), units.clone());
            let machines = Lanes { split: None, make: Box::new(move |_| Ok(Box::new(Fake::new(sh2.clone(), u.clone(), 3)))), open: vec![] };
            let mut w = Writer::new(&s, m, rx, sh, machines, vec![], Brand::Mov, (scale, unit));
            for n in 0..total {
                let pb = w.pixel_buffer_of(n).unwrap();
                w.append_video(n, pb.freeze()).unwrap();
            }
            Box::new(w).finish_named().unwrap();
            assert!(pictures(&f) == want, "{name}: other pictures than were encoded");
            let got = pn_demux::dynamic::read(&f, &|| false).unwrap();
            assert_eq!(got.frames.len() as i64, total);
            for n in 0..total {
                assert_eq!(got.frames[n as usize], pn_model::dynamic_hdr::at(&runs, n), "{name}: frame {n}");
            }
            let b = std::fs::read(&f).unwrap();
            assert_eq!(b.windows(4).any(|w| w == b"cuvv"), got.kinds().contains(&Kind::Vivid), "{name}: the box of HDR Vivid");
            if let Some(at) = b.windows(4).position(|w| w == b"cuvv") {
                assert_eq!(&b[at + 4..at + 10], &[0, 1, 0, 4, 0, 5], "version 1 alone, its provider, its highest version");
            }
            let i = crate::probe(&f).unwrap();
            assert_eq!(i.meta.get("video.dynamic_hdr").map(String::as_str), (!runs.is_empty()).then_some("st2094_40"), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// An encoder of two passes that gives what another program has made.
    struct Twice {
        passes: Vec<Vec<Made>>,
        again: Vec<(i64, i64)>,
        /// Which pass, what it got, what it gave.
        at: Mutex<(usize, Vec<i64>, usize)>,
        sh: Arc<Shared>,
        log: Arc<Mutex<Vec<String>>>,
    }
    impl Twice {
        fn give(&self, upto: usize) {
            let mut g = self.at.lock();
            let units = &self.passes[g.0 - 1];
            while g.2 < upto.min(units.len()) {
                let _ = self.sh.tx.send(Msg::Video(Unit::Made(units[g.2].clone())));
                g.2 += 1;
            }
        }
    }
    impl Machine for Twice {
        fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
            PixelBuffer::new(16, 16, pn_gpu::fourcc(b"420v"))
        }
        fn encode(&self, frame: i64, _: &PixelBuffer, pts: i64, unit: i64, _: i64) -> Result<()> {
            assert_eq!(pts, frame * unit);
            let n = {
                let mut g = self.at.lock();
                g.1.push(frame);
                g.1.len()
            };
            self.give(n.saturating_sub(3));
            Ok(())
        }
        fn complete(&self) -> Result<()> {
            let n = self.at.lock().1.len();
            self.give(n);
            Ok(())
        }
        fn begin_pass(&self, last: bool) -> Result<()> {
            let mut g = self.at.lock();
            *g = (g.0 + 1, vec![], 0);
            self.log.lock().push(format!("begin {} {last}", g.0));
            Ok(())
        }
        fn end_pass(&self, last: bool, _: i64, _: i64) -> Result<Vec<(i64, i64)>> {
            let g = self.at.lock();
            self.log.lock().push(format!("end {} {last} {}", g.0, g.1.len()));
            Ok(if last { vec![] } else { self.again.clone() })
        }
    }
    /// Two passes: what comes again takes its place, sound and pictures lie beside each other, a part that does not fit stays as it was, and a movie whose
    /// passes are not over is none.
    #[test]
    fn two_passes_become_one_movie() {
        let dir = std::env::temp_dir().join(format!("pn-writer-passes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let total = 200i64;
        // (codec, how the first and the second pass are made)
        let cases = [
            ("a.mp4", VideoCodec::H264, "-c:v libx264 -preset ultrafast -bf 2 -g 50 -keyint_min 50 -sc_threshold 0 -pix_fmt yuv420p -crf 40", "-c:v libx264 -preset ultrafast -bf 2 -g 50 -keyint_min 50 -sc_threshold 0 -pix_fmt yuv420p -crf 20"),
            ("b.mov", VideoCodec::Hevc, "-c:v libx265 -preset ultrafast -x265-params keyint=50:min-keyint=50:open-gop=0:scenecut=0:bframes=2:log-level=error -pix_fmt yuv420p -crf 40", "-c:v libx265 -preset ultrafast -x265-params keyint=50:min-keyint=50:open-gop=0:scenecut=0:bframes=2:log-level=error -pix_fmt yuv420p -crf 20"),
        ];
        for (name, codec, one, two) in cases {
            let part = |k: usize, how: &str, a: i64, b: i64| -> Option<(Vec<Made>, Vec<String>)> {
                let f = dir.join(format!("part{k}-{name}"));
                let filter = format!("trim=start_frame={a}:end_frame={b},setpts=PTS-STARTPTS");
                let mut v = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25", "-vf", &filter, "-threads", "4"];
                v.extend(how.split_whitespace());
                v.push(f.to_str().unwrap());
                ffmpeg(&v)?;
                let c = pn_demux::open(&f).unwrap();
                let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
                let first = t.samples.iter().map(|s| s.pts).min().unwrap();
                let units = t.samples.iter().map(|s| Made { frame: a + (s.pts - first) / s.dur as i64, sync: s.sync, data: c.read_sample(t, s).unwrap(), atoms: t.atoms.clone() }).collect();
                Some((units, pictures(&f)))
            };
            let Some((first, shown)) = part(0, one, 0, total) else { return pn_base::skips::missing("ffmpeg") };
            let (b, shown_b) = part(1, two, 50, 100).unwrap();
            let (d, shown_d) = part(2, two, 150, 200).unwrap();
            let again = vec![(50i64, 100i64), (150, 200)];
            let second = [b, d].concat();
            let mut lost = second.clone();
            lost.remove(60);
            let want = |b: bool, d: bool| -> Vec<String> {
                [&shown[..50], if b { &shown_b[..] } else { &shown[50..100] }, &shown[100..150], if d { &shown_d[..] } else { &shown[150..] }].concat()
            };
            // (frames that come again, what the encoder gives for them, what is shown)
            let runs: [(Vec<(i64, i64)>, Vec<Made>, Option<Vec<String>>); 4] =
                [(again.clone(), second.clone(), Some(want(true, true))), (vec![], vec![], Some(want(false, false))), (again.clone(), lost, Some(want(true, false))), (again, second, None)];
            for (run, (again, second, want)) in runs.into_iter().enumerate() {
                let s = WriterSettings { codec, width: 320, height: 180, rate: FrameRate::new(25, 1), primaries: 1, transfer: 1, matrix: 1, audio: AudioCodec::Alac, audio_rate: 48_000, audio_channels: 2, two_passes: true, replace: true, start_timecode: Some(90_000), ..Default::default() };
                let f = dir.join(format!("{run}-{name}"));
                let brand = if name.ends_with("mov") { Brand::Mov } else { Brand::Mp4 };
                let mut m = Muxer::create(&f, brand, true, 1 << 16, Taken::Replace).unwrap();
                let (scale, unit) = timebase(s.rate);
                m.tracks.push(Track::new(Media::Video { w: 320, h: 180 }, scale, unit));
                let a = audio_enc::Encoder::new(&s).unwrap().unwrap();
                let mut t = Track::new(Media::Audio, 48_000, 1);
                t.entry = audio_enc::entry(&s, &a, brand, None);
                if let audio_enc::Encoder::Conv(c) = &a {
                    t.unit = c.frames_per_packet
                }
                m.tracks.push(t);
                let (tx, rx) = crossbeam_channel::bounded(256);
                let sh = Arc::new(Shared { st: Mutex::new(Flow { limit: 16, ..Default::default() }), cv: Condvar::new(), tx });
                let log = Arc::new(Mutex::new(vec![]));
                let mut machine = Some(Twice { passes: vec![first.clone(), second], again: again.clone(), at: Mutex::default(), sh: sh.clone(), log: log.clone() });
                let mut lanes = Lanes { split: None, make: Box::new(move |_| Ok(Box::new(machine.take().context("another encoder")?))), open: vec![] };
                lanes.of(0).unwrap().1.begin_pass(false).unwrap();
                let mut w = Box::new(Writer::new(&s, m, rx, sh, lanes, vec![Stream { enc: a, pending: vec![], channels: 2 }], brand, (scale, unit)));
                let mut todo: Vec<i64> = (0..total).collect();
                let mut seen = vec![];
                loop {
                    for n in &todo {
                        let pb = w.pixel_buffer_of(*n).unwrap();
                        w.append_video(*n, pb.freeze()).unwrap();
                    }
                    seen.push(todo.len());
                    let Some(r) = w.next_pass().unwrap() else { break };
                    todo = r.into_iter().flat_map(|(a, b)| a..b).collect();
                    if want.is_none() {
                        break;
                    }
                }
                let Some(want) = want else {
                    // the second pass was not made
                    let e = w.finish_named().unwrap_err();
                    assert!(format!("{e:#}").contains("pass") && !f.exists(), "{name}: {e:#}");
                    continue;
                };
                for _ in 0..total / 25 {
                    w.append_stream(0, &vec![0.1f32; 48_000 * 2]).unwrap();
                }
                let passes = if again.is_empty() { vec!["begin 1 false".to_string(), "end 1 false 200".into()] } else { vec!["begin 1 false".into(), "end 1 false 200".into(), "begin 2 true".into(), "end 2 true 100".into()] };
                assert_eq!(*log.lock(), passes, "{name} {run}");
                assert!(w.next_pass().unwrap().is_none());
                w.finish_named().unwrap();
                assert!(pictures(&f) == want, "{name} {run}: other pictures than the passes made");
                let i = crate::probe(&f).unwrap();
                assert_eq!((i.video[0].frames, i.start_tc, i.audio.len()), (total, Some(90_000), 1), "{name} {run}");
                // pictures and sound of a moment lie beside each other in the file
                let o = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "packet=codec_type,pts_time,pos", "-of", "csv=p=0"]).arg(&f).output().unwrap();
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                let mut packets: Vec<(u64, bool, f64)> = text.lines().filter(|l| l.starts_with("video") || l.starts_with("audio")).filter_map(|l| {
                    let x: Vec<&str> = l.split(',').collect();
                    Some((x.get(2)?.parse().ok()?, *x.first()? == "video", x.get(1)?.parse().ok()?))
                }).collect();
                packets.sort_by_key(|p| p.0);
                let (mut v, mut a, mut apart) = (0f64, 0f64, 0f64);
                for (_, video, t) in &packets {
                    if *video { v = v.max(*t) } else { a = a.max(*t) }
                    apart = apart.max((v - a).abs());
                }
                // (Apple Lossless: 4096 samples a packet)
                assert!(packets.iter().filter(|p| p.1).count() == 200 && packets.len() == 200 + 94 && apart < 1.0, "{name} {run}: {apart} s apart, {} packets", packets.len());
            }
        }
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".pass")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// The muxer thread on a disk that fills up, fed by hand: no encoder is created. What the writer's caller sees is a full disk.
    #[test]
    fn only_what_was_agreed_is_replaced() {
        let was = Seen::of(Path::new("/"));
        let of = |replace, only| taken(&WriterSettings { replace, only, ..Default::default() });
        assert_eq!((of(false, None), of(false, Some(was)), of(true, None)), (Taken::Number, Taken::Number, Taken::Replace));
        assert_eq!((of(true, Some(was)), of(true, Some(None))), (Taken::Only(was), Taken::Only(None)));
    }
    /// A file of ours with pictures of a software encoder in it: what it says of its colours is what other programs read. Unspecified is no claim,
    /// and the matrix is still said (without the box, AVFoundation reads a small picture with that of SD: 20 255 8 for a pure green).
    #[test]
    fn what_is_not_said_is_not_claimed() {
        let _alone = crate::imp::movie::ALONE.lock();
        let dir = std::env::temp_dir().join(format!("pn-writer-tags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mov");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=green:size=320x180:rate=25,trim=end_frame=3", "-c:v", "prores_ks", "-profile:v", "3"])
            .args(["-threads", "4", "-pix_fmt", "yuv422p10le"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            pn_base::skips::missing("ffmpeg");
            return;
        }
        let c = pn_demux::open(&src).unwrap();
        let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
        for (name, tags) in [("adobe.mov", (2, 2, 1)), ("rec709.mov", (1, 1, 1)), ("p3.mov", (12, 13, 1)), ("rec2020.mov", (9, 1, 9))] {
            let s = WriterSettings { codec: VideoCodec::Prores422Hq, width: 320, height: 180, rate: FrameRate::new(25, 1), primaries: tags.0, transfer: tags.1, matrix: tags.2, ..Default::default() };
            let f = dir.join(name);
            let mut m = Muxer::create(&f, Brand::Mov, true, 0, Taken::Replace).unwrap();
            let (scale, unit) = timebase(s.rate);
            let mut v = Track::new(Media::Video { w: 320, h: 180 }, scale, unit);
            v.entry = video_entry(&s, Brand::Mov, &[]);
            m.tracks.push(v);
            for i in 0..t.samples.len() {
                let mut d = c.read_sample(t, &t.samples[i]).unwrap();
                // as the encoder writes it into every picture: primaries, transfer, matrix
                d[22..25].copy_from_slice(&[tags.0 as u8, tags.1 as u8, tags.2 as u8]);
                m.sample(0, &d, i as i64 * unit as i64, true).unwrap();
            }
            m.finish().unwrap();
            let i = crate::probe(&f).unwrap();
            let got = &i.video[0].tags;
            assert_eq!((got.primaries, got.transfer, got.matrix), tags, "{name}");
            // (our own reader finds the matrix in the pictures too: others look for the box)
            let said = Out::default().raw(b"colrnclc").u16(tags.0).u16(tags.1).u16(tags.2).0;
            assert!(std::fs::read(&f).unwrap().windows(said.len()).any(|w| w == said), "{name}: no box");
            // it is a movie: its pictures are read with that matrix
            assert_eq!(i.video[0].frames, 3);
            crate::open_video(&f, 0, Default::default()).unwrap().get(1).unwrap();
            if let Ok(o) = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=color_primaries,color_transfer", "-of", "csv=p=0"]).arg(&f).output() {
                let said = String::from_utf8_lossy(&o.stdout).into_owned();
                assert_eq!(said.contains("unknown,unknown") || said.contains("unknown\n"), tags.0 == 2, "{name}: {said}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Pixels that are not square: the box says it, the track is as wide as it is seen, other programs and our reader see the shape.
    #[test]
    fn the_shape_of_pixels_is_said() {
        let _alone = crate::imp::movie::ALONE.lock();
        let dir = std::env::temp_dir().join(format!("pn-writer-par-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, args, codec) in [("a.mov", &["-c:v", "prores_ks", "-profile:v", "2", "-pix_fmt", "yuv422p10le"][..], VideoCodec::Prores422), ("b.mp4", &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"], VideoCodec::H264)] {
            let src = dir.join(format!("src-{name}"));
            let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25,trim=end_frame=3", "-threads", "4"]).args(args).arg(&src).status().is_ok_and(|s| s.success());
            if !ok {
                return pn_base::skips::missing("ffmpeg");
            }
            let c = pn_demux::open(&src).unwrap();
            let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
            let brand = if name.ends_with("mov") { Brand::Mov } else { Brand::Mp4 };
            for (par, ratio) in [((4, 3), "4:3"), ((10, 11), "10:11"), ((2, 1), "2:1"), ((1, 1), "1:1")] {
                let s = WriterSettings { codec, width: 320, height: 240, rate: FrameRate::new(25, 1), primaries: 1, transfer: 1, matrix: 1, par, ..Default::default() };
                let f = dir.join(name);
                let mut m = Muxer::create(&f, brand, true, 0, Taken::Replace).unwrap();
                let (scale, unit) = timebase(s.rate);
                let mut v = Track::new(Media::Video { w: 320, h: 240 }, scale, unit);
                (v.entry, v.par) = (video_entry(&s, brand, &t.atoms), par);
                m.tracks.push(v);
                for i in 0..t.samples.len() {
                    m.sample(0, &c.read_sample(t, &t.samples[i]).unwrap(), t.samples[i].pts * unit as i64 / t.samples[i].dur.max(1) as i64, t.samples[i].sync).unwrap();
                }
                m.finish().unwrap();
                let i = crate::probe(&f).unwrap();
                let want = par.0 as f64 / par.1 as f64;
                assert!((i.video[0].par - want).abs() < 1e-6, "{name} {ratio}: {}", i.video[0].par);
                crate::open_video(&f, 0, Default::default()).unwrap().get(1).unwrap();
                // the track, as a player lays it out
                let b = std::fs::read(&f).unwrap();
                let at = b.windows(4).position(|w| w == b"tkhd").unwrap() + 4 + 76;
                let wide = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as f64 / 65536.0;
                assert!((wide - 320.0 * want).abs() < 0.01, "{name} {ratio}: {wide}");
                if let Ok(o) = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=sample_aspect_ratio", "-of", "csv=p=0"]).arg(&f).output() {
                    let said = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    // (square ones are not said)
                    assert!(said == ratio || par == (1, 1) && said == "N/A", "{name}: {said} instead of {ratio}");
                }
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn a_full_disk_reaches_the_caller() {
        let dir = std::env::temp_dir().join(format!("pn-writer-full-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        pn_base::output::simulate_full(&dir, Some(48 << 20));
        let s = WriterSettings { audio: AudioCodec::Pcm24, audio_channels: 2, rate: FrameRate::new(25, 1), ..Default::default() };
        let mut m = Muxer::create(&dir.join("a.mov"), Brand::Mov, true, 0, Taken::Number).unwrap();
        let (scale, unit) = timebase(s.rate);
        m.tracks.push(Track::new(Media::Video { w: 16, h: 16 }, scale, unit));
        let mut t = Track::new(Media::Audio, 48000, 1);
        t.fixed = Some(6);
        m.tracks.push(t);
        let (tx, rx) = crossbeam_channel::bounded(256);
        let sh = Arc::new(Shared { st: Mutex::new(Flow { limit: 8, ..Default::default() }), cv: Condvar::new(), tx: tx.clone() });
        let sh2 = sh.clone();
        let th = std::thread::spawn(move || {
            let r = mux_thread(m, rx, &sh2, &s, Brand::Mov);
            if let Err(e) = &r {
                sh2.fail_with(e)
            }
            r
        });
        // more than waits in memory for the picture
        for _ in 0..40 {
            if tx.send_timeout(Msg::Audio(0, Block::Pcm(vec![0; 6 << 20])), Duration::from_secs(10)).is_err() {
                break;
            }
        }
        drop(tx);
        let _ = sh.tx.send_timeout(Msg::Finish(vec![]), Duration::from_secs(10));
        assert!(th.join().unwrap().is_err());
        let e = sh.check().unwrap_err();
        assert_eq!(io_kind(&e), Some(std::io::ErrorKind::StorageFull), "{e:#}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing stays");
        pn_base::output::simulate_full(&dir, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn timebases_are_exact() {
        for (n, d) in
            [(24, 1), (25, 1), (30, 1), (60, 1), (24000, 1001), (30000, 1001), (60000, 1001), (120000, 1001), (15, 2), (29733, 1000)]
        {
            let (s, u) = timebase(FrameRate::new(n, d));
            assert_eq!(s as u64 * d as u64, u as u64 * n as u64);
            assert!(s >= 600 && s <= i32::MAX as u32);
        }
    }
}
