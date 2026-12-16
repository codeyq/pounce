//! Media I/O: hardware decode (VideoToolbox) with a global frame cache, audio decode/conform, stills, thumbnails, movie writing.
//! CONTRACT file — types and signatures are fixed; bodies are implemented by the media engineer in submodules.
use pn_base::*;
pub use pn_gpu::{NewPixelBuffer, PixelBuffer, Tex};
pub use pn_model::Pictures;
use pn_model::{Decode, MediaInfo, VideoStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ------------------------------------------------------------------ decoded frames
/// Plane layout of a decoded frame, as needed by the shader. `chroma_w`/`chroma_h` are subsampling divisors: (2, 2) is 4:2:0, (2, 1) 4:2:2, (1, 1) 4:4:4.
/// Frames keep the precision and range the codec produces; nothing is converted before the shader.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// 2 planes Y + CbCr, 8-bit (R8/RG8) or 10..16-bit MSB-aligned (R16/RG16).
    BiPlanar { chroma_w: u8, chroma_h: u8, bits: u8 },
    /// 3 planes: Y + CbCr + alpha (ProRes 4444, HEVC with alpha).
    BiPlanarAlpha { chroma_w: u8, chroma_h: u8, bits: u8 },
    /// Packed RGBA, already RGB (stills, RAW development, generators).
    Rgba,
    /// Single-plane Bayer mosaic (ProRes RAW), pattern 0 RGGB 1 GRBG 2 GBRG 3 BGGR.
    Bayer { pattern: u8 },
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FrameColor {
    /// H.273 matrix coefficients: 1 = 709, 6 = 601, 9 = 2020 NCL, 0 = RGB.
    pub matrix: u16,
    pub full_range: bool,
    /// Chroma siting: 0 left (MPEG-2/H.264 default), 1 center, 2 top-left.
    pub siting: u8,
    /// Alpha is premultiplied.
    pub premultiplied: bool,
    /// Camera raw: gains (red, 1, blue, overall), camera RGB -> linear Rec.2020 matrix (row major), black and white level in sampled values.
    pub raw_gain: [f32; 4],
    pub raw_matrix: [f32; 9],
    pub raw_levels: [f32; 2],
    /// The light that the recording is balanced for; 0 = not said.
    pub raw_kelvin: f32,
}
impl Default for FrameColor {
    fn default() -> Self {
        FrameColor {
            matrix: 1,
            full_range: false,
            siting: 0,
            premultiplied: false,
            raw_gain: [1.0; 4],
            raw_matrix: [1., 0., 0., 0., 1., 0., 0., 0., 1.],
            raw_levels: [0., 1.],
            raw_kelvin: 0.,
        }
    }
}
pub struct VideoFrame {
    pub pb: PixelBuffer,
    pub index: i64,
    pub pts: Time,
    pub dur: Time,
    /// Display size before rotation; planes may be larger (coded size) — sample inside `crop` (x, y, w, h in luma pixels).
    pub crop: [f32; 4],
    pub layout: Layout,
    pub color: FrameColor,
    /// Metal views of each plane (zero copy).
    pub planes: Vec<Tex>,
    /// Not the picture the file should have here: its data is damaged (or a member of an image sequence is missing) and a neighbour stands in,
    /// or it was decoded from damaged references. Good enough to look at, never to be rendered without saying so.
    pub concealed: bool,
}
impl VideoFrame {
    pub fn bytes(&self) -> u64 {
        self.planes.iter().map(|t| t.width() as u64 * t.height() as u64 * pn_gpu::bytes_per_pixel(t.format()) as u64).sum()
    }
}
pub use imp::Pages;
pub type FrameRef = Arc<VideoFrame>;

// ------------------------------------------------------------------ what can go wrong
/// Why a picture or sound could not be had.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// There is no such file.
    Missing,
    /// The file is on a volume that is not there at the moment.
    NotMounted,
    /// There is no permission to read the file.
    Forbidden,
    /// The file cannot be read for another reason: disk or network failure, a file cut short or exchanged. It may be readable again later.
    Unreadable,
    /// The data is there but cannot be decoded.
    #[default]
    Damaged,
    /// There is no decoder for this format.
    Decoder,
    /// The decoders of the system fail or are not there at the moment, which says nothing about the file. It may work again any time.
    Unavailable,
    /// Not answered in time.
    Late,
    /// Whoever asked does not want it any more.
    Cancelled,
}
impl Fault {
    /// As it is written everywhere.
    pub fn word(self) -> &'static str {
        match self {
            Fault::Missing => "missing",
            Fault::NotMounted => "not_mounted",
            Fault::Forbidden => "forbidden",
            Fault::Unreadable => "unreadable",
            Fault::Damaged => "damaged",
            Fault::Decoder => "decoder",
            Fault::Unavailable => "unavailable",
            Fault::Late => "late",
            Fault::Cancelled => "cancelled",
        }
    }
    /// The file cannot be read, whatever is in it.
    pub fn of_file(self) -> bool {
        matches!(self, Fault::Missing | Fault::NotMounted | Fault::Forbidden | Fault::Unreadable)
    }
    /// What an error of the operating system about a file comes to.
    pub(crate) fn of_io(path: &Path, e: &std::io::Error) -> Fault {
        match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory if absent_volume(path).is_some() => Fault::NotMounted,
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Fault::Missing,
            std::io::ErrorKind::PermissionDenied => Fault::Forbidden,
            _ => Fault::Unreadable,
        }
    }
}
/// Folders that stand for volumes, in tests: what is below one that is not there is on a volume that is not mounted. (No volume of anybody is taken away for it.)
static STAND_INS: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(vec![]);
#[doc(hidden)]
pub fn pretend_volume(root: &Path) {
    STAND_INS.lock().unwrap_or_else(|e| e.into_inner()).push(root.into())
}
/// The folder under which the volume of a path lies, whether it is there or not; None: the disk of the system, or one that is mounted elsewhere.
pub fn volume_root(path: &Path) -> Option<std::path::PathBuf> {
    let s = STAND_INS.lock().unwrap_or_else(|e| e.into_inner());
    let one = s.iter().find(|r| path.starts_with(r)).cloned();
    one.or_else(|| Some(Path::new("/Volumes").join(path.strip_prefix("/Volumes").ok()?.components().next()?)))
}
/// The name of the volume a path is on, when that is not there.
fn absent_volume(path: &Path) -> Option<String> {
    if let Some(r) = volume_root(path).filter(|r| !r.starts_with("/Volumes")) {
        return (!r.exists()).then(|| pn_base::file_name(&r.to_string_lossy()).to_string());
    }
    let name = path.strip_prefix("/Volumes").ok()?.components().next()?.as_os_str();
    let root = Path::new("/Volumes").join(name);
    // what is left of a volume that went away is an empty folder, on the same device as its parent
    use std::os::unix::fs::MetadataExt;
    let here = |m: &std::fs::Metadata| std::fs::metadata("/Volumes").is_ok_and(|v| v.dev() == m.dev());
    let gone = match std::fs::symlink_metadata(&root) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(m) => m.is_dir() && here(&m) && std::fs::read_dir(&root).is_ok_and(|mut d| d.next().is_none()),
    };
    gone.then(|| name.to_string_lossy().into_owned())
}
/// Whether a file can be read; opens it for that.
pub fn reach(path: &Path) -> std::result::Result<(), MediaError> {
    reach_as(path, Pictures::Auto)
}
/// The same of pictures: a sequence can be read where one of them can.
pub fn reach_as(path: &Path, how: Pictures) -> std::result::Result<(), MediaError> {
    let one = |p: &Path| -> std::io::Result<()> {
        // a folder that is a medium (RED, Blackmagic RAW); a pipe would wait for its writer
        match std::fs::metadata(p)? {
            m if m.is_dir() => std::fs::read_dir(p).map(drop),
            _ => pn_base::bounded::open(p).map(drop),
        }
    };
    let Err(e) = one(path) else { return Ok(()) };
    // the pattern of an image sequence is no file: its first picture stands for it
    if let Some(first) = imp::first_of_run(path, how) {
        return one(&first).map_err(|e| unreached(&first, &e));
    }
    Err(unreached(path, &e))
}
pub(crate) fn unreached(path: &Path, e: &std::io::Error) -> MediaError {
    let (f, p) = (Fault::of_io(path, e), path.display());
    let text = match f {
        Fault::Missing => format!("{p} is missing"),
        Fault::NotMounted => format!("{p} is not available: the volume '{}' is not mounted", absent_volume(path).unwrap_or_default()),
        Fault::Forbidden => format!("there is no permission to read {p}"),
        _ => format!("{p} cannot be read: {e}"),
    };
    MediaError::new(f, text)
}
/// An error of opening a file says what it is about from the start.
fn explained(path: &Path, how: Pictures, e: AnyError) -> AnyError {
    match MediaError::of(&e) {
        Some(f) if f != Fault::Unreadable => e,
        f => match reach_as(path, how) {
            Err(m) => m.into(),
            Ok(()) if f.is_some() => e,
            Ok(()) => MediaError::from_error(e).into(),
        },
    }
}
/// Errors about frames and sound carry a `Fault` somewhere in their chain.
#[derive(Clone, Debug)]
pub struct MediaError {
    pub fault: Fault,
    pub text: String,
}
impl MediaError {
    pub fn new(fault: Fault, text: impl Into<String>) -> MediaError {
        MediaError { fault, text: text.into() }
    }
    pub fn cancelled(why: &str) -> MediaError {
        MediaError::new(Fault::Cancelled, format!("cancelled: {why}"))
    }
    /// The fault an error is about, if it is one of these.
    pub fn of(e: &AnyError) -> Option<Fault> {
        e.chain().find_map(|c| c.downcast_ref::<MediaError>()).map(|e| e.fault)
    }
    /// Errors of the operating system mean unreadable, others damaged.
    pub(crate) fn from_error(e: AnyError) -> MediaError {
        Self::from_ref(&e)
    }
    pub(crate) fn from_ref(e: &AnyError) -> MediaError {
        MediaError::new(Self::fault(e), format!("{e:#}"))
    }
    /// The fault of any error about media.
    pub fn fault(e: &AnyError) -> Fault {
        let io = || e.chain().find_map(|c| c.downcast_ref::<std::io::Error>()).map(|e| Fault::of_io(Path::new(""), e));
        Self::of(e).or_else(io).unwrap_or(Fault::Damaged)
    }
}
impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl std::error::Error for MediaError {}
/// Frames [from, to) of a stream that could not be had so far, and why.
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Damage {
    pub from: i64,
    pub to: i64,
    pub fault: Fault,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct OpenOptions {
    /// Decode at reduced size when the codec supports it (ProRes): 1, 2, 4.
    pub downscale: u8,
    /// What was chosen about the file (pictures: runs, RAW development, layers).
    pub decode: Decode,
    /// Vector graphics: what of it is drawn, and how large.
    pub view: View,
}
/// A part of a vector graphic at a size: as a whole it would be `long` pixels long, and of its `1 << level` parts a side it is those from `at` on,
/// `n` of them. `long` 0: all of it, at the size it has by itself.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct View {
    pub long: u32,
    pub level: u8,
    pub at: [u16; 2],
    pub n: [u16; 2],
}
impl View {
    /// Pixels a side that a texture has at the most.
    pub const MOST: u32 = 16384;
    /// Size of the whole of a drawing of this shape, and what of it is drawn: x, y, width, height.
    pub fn pixels(&self, w: f64, h: f64) -> ([u32; 2], [u32; 4]) {
        let k = self.long as f64 / w.max(h);
        let all = [w, h].map(|v| ((v * k).round() as u32).max(1));
        let parts = (1u64 << self.level.min(16)) as f64;
        let edge = |i: usize, p: u32| (all[i] as f64 * p as f64 / parts) as u32;
        let from = [0, 1].map(|i| edge(i, self.at[i] as u32).min(all[i] - 1));
        let to = [0, 1].map(|i| edge(i, self.at[i] as u32 + self.n[i] as u32).clamp(from[i] + 1, all[i]));
        (all, [from[0], from[1], to[0] - from[0], to[1] - from[1]])
    }
}
/// The file is a vector graphic, which is as sharp as it is drawn large.
pub fn is_vector(path: &Path) -> bool {
    imp::is_vector(path)
}
/// An animation that is drawn at the size that is wanted (Lottie).
pub fn is_lottie(path: &Path) -> bool {
    imp::is_lottie(path)
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Background,
    Prefetch,
    Interactive,
}

/// How frames are needed: how urgently, for how long at most, and whether they still are.
#[derive(Copy, Clone)]
pub struct Ask<'a> {
    /// Interactive for what a person looks at, Background for renders and analysis.
    pub prio: Priority,
    pub limit: std::time::Duration,
    /// Asked every few milliseconds; true ends the wait.
    pub stop: Option<&'a dyn Fn() -> bool>,
}
impl Default for Ask<'_> {
    fn default() -> Self {
        Ask { prio: Priority::Interactive, limit: std::time::Duration::from_secs(30), stop: None }
    }
}
pub use imp::{Ticket, Work};
/// Frames that must be had, of any number of sources at once: decoded in parallel, never dropped for newer requests, answered one for one.
/// The sources stay open until it returns. Blocks; not for callbacks of `VideoSource::request`.
pub fn need(frames: &[(Arc<dyn VideoSource>, i64)], ask: &Ask) -> Vec<Result<FrameRef>> {
    imp::need(frames, ask)
}

/// Random-access video decoder for one stream of one file, shared by every clip that uses it. Thread-safe.
/// Maintains several decode cursors so that forward playback, reverse playback, scrubbing and multiple clips of the same file all stay fast;
/// all frames go through a global LRU cache with a byte budget.
pub trait VideoSource: Send + Sync {
    fn info(&self) -> &VideoStream;
    fn frame_count(&self) -> i64;
    /// Frame shown at media time t (clamped to valid range).
    fn frame_at(&self, t: Time) -> i64;
    fn frame_pts(&self, i: i64) -> Time;
    /// Cache only, never blocks.
    fn try_get(&self, i: i64) -> Option<FrameRef>;
    /// Cache only: the exact frame, else the nearest cached one at most `max_dist` frames away (shuttling, scrubbing placeholders).
    fn try_get_near(&self, i: i64, max_dist: i64) -> Option<FrameRef> {
        let _ = max_dist;
        self.try_get(i)
    }
    /// Blocking decode (seek + decode forward when needed), as `need` with the usual limit. Reading errors are errors; data that cannot be
    /// decoded gives a concealed frame.
    fn get(&self, i: i64) -> Result<FrameRef>;
    /// The frame must be had: never dropped while the ticket is alive.
    fn want(&self, i: i64, prio: Priority, t: Ticket) {
        let _ = prio;
        t.answer(self.get(i))
    }
    /// Skimming: async and droppable, the latest wins; done runs on a decoder thread. Requests that became stale end with an error that says
    /// "cancelled".
    fn request(&self, i: i64, prio: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>);
    /// Prefetch window for playback. `stream` identifies the caller (clip instance) so that cursors are not stolen from each other;
    /// dir +1 forward, -1 reverse (decodes whole GOPs backwards), 0 stop. Step > 1 skips frames (fast shuttle: only keyframes when step is large).
    fn hint(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32);
    /// `hint` for work that must not slow down what a person watches (Background), or for playback (Interactive).
    fn hint_as(&self, prio: Priority, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        let _ = prio;
        self.hint(stream, next, dir, ahead, step)
    }
    /// `hint_as` for a render, which uses every picture once: what it has passed does not stay in memory.
    fn hint_once(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.hint_as(Priority::Background, stream, next, dir, ahead, step)
    }
    /// A picture that was had for one use (a photo that is written) does not stay in memory.
    fn forget(&self, _i: i64) {}
    /// What was found unreadable or undecodable so far, in order.
    fn damage(&self) -> Vec<Damage> {
        vec![]
    }
    /// Why another picture stands in for a frame, where the source can say it.
    fn instead(&self, i: i64) -> Option<String> {
        let _ = i;
        None
    }
    fn is_hardware(&self) -> bool;
    /// Refused when the file is not the one any more that was opened: what was measured then is of nothing that has a name.
    fn unchanged(&self) -> Result<()> {
        Ok(())
    }
}
pub mod cache {
    /// Global decoded-frame cache statistics.
    #[derive(Copy, Clone, Debug, Default, serde::Serialize)]
    pub struct Stats {
        pub bytes: u64,
        pub budget: u64,
        pub frames: u64,
        pub hits: u64,
        pub misses: u64,
        pub decoded: u64,
        pub evicted: u64,
        /// The most bytes there were since it was empty, for tests.
        #[serde(skip)]
        pub most: u64,
    }
    pub use crate::imp::{cache_budget as set_budget, cache_clear as clear, cache_stats as stats};
}
// ------------------------------------------------------------------ audio
/// Decoded audio of one stream, conformed to a sample rate as f32, backed by an on-disk cache (memory mapped) so that any range can be read
/// instantly and without blocking from the mixer thread. Conforming runs in the background the first time.
/// Frame 0 is media time 0, the first picture of the file: sound that starts later is preceded by silence, sound before it is cut.
pub trait AudioAsset: Send + Sync {
    fn sample_rate(&self) -> u32;
    fn channels(&self) -> u32;
    /// Total frames (final value known from the container before conforming finishes).
    fn frames(&self) -> i64;
    /// Frames already available from the start.
    fn ready(&self) -> i64;
    /// Interleaved channels() × n samples starting at frame `start`; out-of-range or not-yet-ready parts are silence. Never blocks on decode, realtime safe after first touch.
    fn read(&self, start: i64, out: &mut [f32]);
    /// Block until frame range is ready (export). An error when the sound could not be read; opening it again later tries again.
    fn wait_ready(&self, up_to: i64) -> Result<()>;
    /// The same, but gives up (`Fault::Cancelled`) soon after `stop` becomes true.
    fn wait_until(&self, up_to: i64, _stop: &dyn Fn() -> bool) -> Result<()> {
        self.wait_ready(up_to)
    }
    /// Ranges that are silent because their data cannot be decoded (known once they are ready).
    fn damage(&self) -> Vec<Damage> {
        vec![]
    }
    /// Min/max peaks per channel: level 0 = 256 frames per bin, each next level 4× coarser. Appends (min, max) pairs for bins [a, b).
    fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>);
    /// The RMS of the same bins. (Kept beside the peaks; who keeps none reads the samples.)
    fn rms(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<f32>) {
        let (per, ch, n) = (256i64 << (2 * level), self.channels().max(1) as usize, self.frames());
        for i in a..b {
            let (from, to) = ((i * per).clamp(0, n), ((i + 1) * per).clamp(0, n));
            let (mut at, mut sq, mut buf) = (from, 0f64, vec![0f32; 4096 * ch]);
            while at < to {
                let k = (to - at).min(4096) as usize;
                self.read(at, &mut buf[..k * ch]);
                sq += buf[..k * ch].iter().skip(channel as usize).step_by(ch).map(|v| (*v as f64).powi(2)).sum::<f64>();
                at += k as i64;
            }
            out.push((sq / (to - from).max(1) as f64).sqrt() as f32)
        }
    }
    fn peak_levels(&self) -> u32;
}
// ------------------------------------------------------------------ images
/// CPU image: RGBA f32, row-major, scene/display meaning given by `color_space` (registry id).
#[derive(Clone, Debug, Default)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[f32; 4]>,
    pub color_space: String,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    Png8,
    Png16,
    Jpeg,
    Heic,
    Tiff8,
    Tiff16,
    Exr,
    Dpx10,
    Dpx12,
    Dpx16,
    /// 10 bits of film log, and nothing else.
    Cineon,
    /// A JPEG 2000 codestream of 12 bits, reversible: what has 12 bits comes back exactly.
    J2c,
    /// The same in HTJ2K (ISO/IEC 15444-15), which is written and read many times faster.
    Htj2k,
}
impl ImageFormat {
    /// A codestream of JPEG 2000, in either coding.
    pub fn is_j2k(self) -> bool {
        matches!(self, ImageFormat::J2c | ImageFormat::Htj2k)
    }
}
// ------------------------------------------------------------------ writing
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    #[default]
    Hevc,
    Hevc10,
    Hevc42210,
    Prores422Proxy,
    Prores422Lt,
    Prores422,
    Prores422Hq,
    Prores4444,
    Prores4444Xq,
    Av1,
    #[serde(rename = "av1_10")]
    Av1Ten,
    Vp9,
    #[serde(rename = "vp9_10")]
    Vp9Ten,
    /// VC-3 (SMPTE ST 2019-1) in MXF, by the names of its classes: 8 bits 4:2:2 of three sizes, 10 bits 4:2:2, 10 bits Y'CbCr 4:4:4.
    DnxhrLb,
    DnxhrSq,
    DnxhrHq,
    DnxhrHqx,
    #[serde(rename = "dnxhr_444")]
    Dnxhr444,
    /// JPEG 2000 (Part 1) and HTJ2K, 4:2:2 of 10 bits, in MXF.
    Jpeg2000,
    Htj2k,
}
impl VideoCodec {
    /// Preferred encoder input pixel format.
    pub fn pixel_format(self) -> u32 {
        use VideoCodec::*;
        pn_gpu::fourcc(match self {
            H264 | Hevc | Av1 | Vp9 => b"420v",
            Hevc10 | Av1Ten | Vp9Ten => b"x420",
            Hevc42210 | Prores422Proxy | Prores422Lt | Prores422 | Prores422Hq => b"x422",
            Prores4444 | Prores4444Xq => b"x444",
            DnxhrLb | DnxhrSq | DnxhrHq => b"422v",
            DnxhrHqx => b"x422",
            Dnxhr444 => b"x444",
            Jpeg2000 | Htj2k => b"x422",
        })
    }
    /// VC-3, written by the processor into MXF.
    pub fn is_vc3(self) -> bool {
        use VideoCodec::*;
        matches!(self, DnxhrLb | DnxhrSq | DnxhrHq | DnxhrHqx | Dnxhr444)
    }
    /// JPEG 2000 of Pounce's own encoder, in MXF.
    pub fn is_j2k(self) -> bool {
        matches!(self, VideoCodec::Jpeg2000 | VideoCodec::Htj2k)
    }
    /// Written into MXF and nothing else.
    pub fn is_mxf(self) -> bool {
        self.is_vc3() || self.is_j2k()
    }
    pub fn is_prores(self) -> bool {
        use VideoCodec::*;
        matches!(self, Prores422Proxy | Prores422Lt | Prores422 | Prores422Hq | Prores4444 | Prores4444Xq)
    }
    pub fn is_av1(self) -> bool {
        matches!(self, VideoCodec::Av1 | VideoCodec::Av1Ten)
    }
    pub fn is_vp9(self) -> bool {
        matches!(self, VideoCodec::Vp9 | VideoCodec::Vp9Ten)
    }
    /// The processor encodes it, not the hardware.
    pub fn is_soft(self) -> bool {
        self.is_av1() || self.is_vp9()
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    None,
    #[default]
    Aac,
    Pcm16,
    Pcm24,
    Pcm32f,
    Alac,
    Opus,
}
/// HDR10: what the display could show that the picture was graded on. Its white is D65.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasterDisplay {
    #[default]
    P3D65,
    Bt2020,
    Bt709,
}
impl MasterDisplay {
    /// Chromaticities of red, green and blue.
    pub fn primaries(self) -> [[f64; 2]; 3] {
        match self {
            MasterDisplay::P3D65 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]],
            MasterDisplay::Bt2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]],
            MasterDisplay::Bt709 => [[0.640, 0.330], [0.300, 0.600], [0.150, 0.060]],
        }
    }
}
/// A file that holds sound only.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundFormat {
    #[default]
    Wav,
    Aiff,
    M4a,
    Flac,
    Mp3,
}
impl SoundFormat {
    pub const ALL: [SoundFormat; 5] = [SoundFormat::Wav, SoundFormat::Aiff, SoundFormat::M4a, SoundFormat::Flac, SoundFormat::Mp3];
    pub fn ext(self) -> &'static str {
        ["wav", "aiff", "m4a", "flac", "mp3"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["WAV", "AIFF", "M4A", "FLAC", "MP3"][self as usize]
    }
    pub fn of_ext(ext: &str) -> Option<SoundFormat> {
        Some(match ext {
            "wav" | "wave" => SoundFormat::Wav,
            "aiff" | "aif" | "aifc" => SoundFormat::Aiff,
            "m4a" => SoundFormat::M4a,
            "flac" => SoundFormat::Flac,
            "mp3" => SoundFormat::Mp3,
            _ => return None,
        })
    }
    /// What it holds.
    pub fn takes(self, c: AudioCodec) -> bool {
        use AudioCodec::*;
        match self {
            SoundFormat::Wav | SoundFormat::Aiff => matches!(c, Pcm16 | Pcm24 | Pcm32f),
            SoundFormat::M4a => matches!(c, Aac | Alac),
            SoundFormat::Flac => matches!(c, Pcm16 | Pcm24),
            SoundFormat::Mp3 => c != None,
        }
    }
    /// What it holds when nothing is said.
    pub fn usual(self) -> AudioCodec {
        if matches!(self, SoundFormat::M4a | SoundFormat::Mp3) { AudioCodec::Aac } else { AudioCodec::Pcm24 }
    }
}
#[derive(Clone, Debug, Default)]
pub struct SoundSettings {
    pub format: SoundFormat,
    /// PCM: the depth, also of FLAC; AAC or Apple Lossless in M4A.
    pub codec: AudioCodec,
    pub rate: u32,
    pub channels: u32,
    /// bit/s of AAC and MP3.
    pub bitrate: u32,
    pub tags: Vec<(String, String)>,
    /// JPEG or PNG file.
    pub cover: Vec<u8>,
    /// Of M4A: beginning and title.
    pub chapters: Vec<(Time, String)>,
    pub taken: Taken,
}
/// Writes interleaved samples; the file appears when it is finished.
pub trait SoundWriter: Send {
    fn write(&mut self, x: &[f32]) -> Result<()>;
    /// Bytes of the file and the name it got.
    fn finish(self: Box<Self>) -> Result<(u64, PathBuf)>;
}
/// This Mac can write it (FLAC needs an encoder of the system).
pub fn can_write_sound(f: SoundFormat) -> bool {
    imp::write_sound::can_write(f)
}
pub fn create_sound(path: &Path, s: &SoundSettings) -> Result<Box<dyn SoundWriter>> {
    imp::write_sound::create(path, s).with_context(|| format!("cannot create {}", path.display()))
}
/// Why a file like this cannot be written, with what can; None: it can. (The encoders of the system are asked.)
pub fn sound_problem(s: &SoundSettings) -> Option<String> {
    imp::write_sound::problem(s)
}
/// Chunks with tags that follow the sound of a WAV file.
pub fn wav_tags(tags: &[(String, String)], cover: &[u8]) -> Vec<u8> {
    imp::write_sound::wav_tags(tags, cover)
}
/// What is wrong with the profile and level of a movie, in words that say what would hold it.
pub fn level_problem(s: &WriterSettings) -> Option<String> {
    imp::level_problem(s)
}
pub use imp::{Split, engines};
/// What a movie holds of a constant rate, read from the file.
pub use imp::{AHEAD, Held, held};
/// Whether the encoder of this Mac takes two passes of a movie (asked once with a session that encodes nothing, and kept).
pub use imp::{TwoPasses, simulate_two_passes, two_passes};
/// Pictures in the place of others inside a movie whose pictures stand alone.
pub use imp::patch;
/// Pictures of a recording as they are coded.
pub use imp::{Copyable, Packet};
pub use imp::same_language;
/// What macOS makes of the pictures of a movie: projection, eyes, lenses.
pub use imp::immersive::read_by_system;
/// Subtitles of one language: times from the beginning of the movie.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextTrack {
    /// BCP 47, "" = not known.
    pub language: String,
    pub cues: Vec<(Time, Time, String)>,
}
/// Profiles of H.264.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[default]
    Auto,
    Baseline,
    Main,
    High,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WriterSettings {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    /// bits/s; 0 = use quality.
    pub bitrate: u64,
    /// 0..1 constant quality when bitrate is 0.
    pub quality: f32,
    /// Keyframe interval in seconds, 0 = codec default; 1 frame when `all_intra`.
    pub gop_secs: f32,
    pub all_intra: bool,
    pub b_frames: bool,
    /// The encoder's mode of quality, with a look ahead, in place of its fast one.
    pub multi_pass: bool,
    /// Every frame is encoded twice: the first time the encoder finds out where the bits are needed.
    pub two_passes: bool,
    /// Nothing is encoded: pictures come as they are coded (`MovieWriter::append_packet`).
    pub copies: bool,
    /// The bit rate is the cap of every moment, not its average (`Held`).
    pub constant: bool,
    pub profile: Profile,
    /// Ten times the level of H.264 (41 = 4.1); 0 = the lowest that fits.
    pub level: u8,
    /// Width and height of a pixel.
    pub par: (u32, u32),
    pub primaries: u16,
    pub transfer: u16,
    pub matrix: u16,
    pub full_range: bool,
    /// HDR10: mastering peak/min nits and MaxCLL/MaxFALL; 0 = omit.
    pub master_max: f32,
    pub master_min: f32,
    pub master_display: MasterDisplay,
    pub max_cll: f32,
    pub max_fall: f32,
    pub audio: AudioCodec,
    pub audio_rate: u32,
    pub audio_channels: u32,
    pub audio_bitrate: u32,
    pub start_timecode: Option<i64>,
    pub drop_frame: bool,
    /// Subtitle tracks inside the movie.
    pub subtitles: Vec<TextTrack>,
    /// They are written as WebVTT (MP4 only).
    pub webvtt: bool,
    /// Closed captions (CEA-608, CEA-708) of every frame.
    #[serde(skip)]
    pub captions: Option<std::sync::Arc<pn_cea::stream::Stream>>,
    /// ("title", ..), ("com.apple.quicktime.software", ..)
    pub metadata: Vec<(String, String)>,
    pub faststart: bool,
    /// What is there already may be replaced; else the movie gets the next free number.
    pub replace: bool,
    /// Transparency is kept (ProRes 4444, HEVC 8 bit): Some(colours are premultiplied).
    pub alpha: Option<bool>,
    /// Audio streams, of `audio_channels` where they say nothing else; empty = one.
    pub streams: Vec<StreamLabel>,
    /// Beginning and title.
    pub chapters: Vec<(Time, String)>,
    /// The picture is everything around (equirectangular), and the file says it.
    #[serde(default)]
    pub sphere: bool,
    /// It is the half in front (VR180: half-equirectangular), and the file says it.
    #[serde(default)]
    pub half: bool,
    /// Of a picture of everything around: both eyes in it, the left one above (1) or at the left (2); 0: one (`st3d` of Spherical Video V2).
    #[serde(default)]
    pub layout: u8,
    /// Both eyes are in it (MV-HEVC), and how they lie.
    #[serde(default)]
    pub eyes: Option<pn_model::around::Stereo>,
    /// JPEG or PNG file.
    pub cover: Vec<u8>,
    /// Several encoders at once; None: one.
    pub split: Option<Split>,
    /// Dynamic HDR metadata of frames (`pn_model::dynamic_hdr`): in a SEI in front of every picture of HEVC that has some.
    #[serde(default)]
    pub dynamic: Vec<pn_model::dynamic_hdr::Run>,
    /// The system makes metadata of Dolby Vision, profile 8.4, for every picture of HLG (HEVC of 10 bits), and the movie says so.
    #[serde(default)]
    pub dolby_vision: bool,
    /// MXF: OP-Atom, a file for the pictures and one for every stream of sound, in place of OP1a.
    #[serde(default)]
    pub op_atom: bool,
    /// A package for cinemas (a folder `.dcp`) in place of a movie file.
    #[serde(default)]
    pub dcp: Option<DcpPackage>,
    /// An interoperable master (a folder `.imf`) in place of a movie file.
    #[serde(default)]
    pub imf: Option<ImfPackage>,
    /// With `replace`: only this file as it was then (None = nothing was there); None = whatever is there.
    #[serde(skip)]
    pub only: Option<Option<Seen>>,
    /// With `only`: the other files of the folder as they were then, of a movie that is several files (OP-Atom).
    #[serde(skip)]
    pub beside: std::sync::Arc<std::collections::HashMap<std::path::PathBuf, Seen>>,
    /// JPEG 2000 and HTJ2K in MXF: bits of a sample, 8, 10, 12 or 16; 0: 10.
    #[serde(default)]
    pub j2k_bits: u8,
    /// A recording, its sound uncompressed where it has some: it goes onto the disk as it comes, and what is there when something goes wrong is a movie (`MovieWriter::finish_kept`).
    #[serde(skip)]
    pub keeps: bool,
    /// What the movie says of how it was made (C2PA), in MOV and MP4.
    #[serde(skip)]
    pub credentials: Option<pn_demux::credentials::Wanted>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StreamLabel {
    pub name: String,
    /// ISO 639-2 ("eng", "zho"); "" = not stated.
    pub language: String,
    /// Of a stream with channels of its own, which the file says one by one (`chan`); 0: those of the movie.
    pub channels: u32,
    /// What these are (`pn_demux::layout_of`); 0: as so many channels usually lie.
    pub layout: u32,
}
impl Default for WriterSettings {
    fn default() -> Self {
        WriterSettings {
            codec: VideoCodec::Hevc10,
            width: 3840,
            height: 2160,
            rate: FrameRate::new(60, 1),
            bitrate: 0,
            quality: 0.75,
            gop_secs: 1.0,
            all_intra: false,
            b_frames: true,
            multi_pass: false,
            two_passes: false,
            copies: false,
            constant: false,
            profile: Profile::Auto,
            level: 0,
            par: (1, 1),
            primaries: 1,
            transfer: 1,
            matrix: 1,
            full_range: false,
            master_max: 0.,
            master_min: 0.,
            master_display: MasterDisplay::default(),
            max_cll: 0.,
            max_fall: 0.,
            audio: AudioCodec::Aac,
            audio_rate: 48000,
            audio_channels: 2,
            audio_bitrate: 320_000,
            start_timecode: None,
            drop_frame: false,
            subtitles: vec![],
            webvtt: false,
            captions: None,
            metadata: vec![],
            faststart: true,
            replace: false,
            alpha: None,
            streams: vec![],
            chapters: vec![],
            sphere: false,
            half: false,
            layout: 0,
            eyes: None,
            cover: vec![],
            split: None,
            dynamic: vec![],
            dolby_vision: false,
            op_atom: false,
            dcp: None,
            imf: None,
            only: None,
            beside: Default::default(),
            j2k_bits: 0,
            keeps: false,
            credentials: None,
        }
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum AnimationKind {
    #[default]
    Gif,
    Apng,
    Webp,
    Heics,
}
#[derive(Clone, Debug)]
pub struct AnimationSettings {
    pub format: AnimationKind,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    /// 0 = for ever.
    pub plays: u32,
    /// Pictures have transparent places.
    pub alpha: bool,
    /// GIF: 2 to 256.
    pub colors: u32,
    /// GIF: 0 error diffusion, 1 ordered, 2 none.
    pub dither: u8,
    /// HEIC sequences.
    pub quality: f32,
    /// What is there already may be replaced; else the file gets the next free number.
    pub replace: bool,
    /// With `replace`: only this file as it was then (None = nothing was there); None = whatever is there.
    pub only: Option<Option<Seen>>,
}
/// Writes an animated picture: `add` every picture in order, then `finish`. Dropped before that, nothing stays.
pub use imp::{Animation, animation_size};
/// Whether a JPEG stops before its end.
pub use imp::{jpeg_cut, jpeg_file_cut, photo_cut};
/// Hardware-encoding movie writer (.mov/.mp4 by extension). Appends may come from one thread; encoding is asynchronous with back-pressure.
pub trait MovieWriter: Send {
    /// Recycled IOSurface-backed buffer in the encoder's pixel format (render into its planes with Metal, freeze it when the GPU is done).
    fn pixel_buffer(&self) -> Result<NewPixelBuffer>;
    /// A buffer for this frame: the same, or one of the encoder that the frame goes to.
    fn pixel_buffer_of(&mut self, n: i64) -> Result<NewPixelBuffer> {
        let _ = n;
        self.pixel_buffer()
    }
    /// Presentation order; frame number n is presented at rate.from_frame(n).
    fn append_video(&mut self, n: i64, pb: PixelBuffer) -> Result<()>;
    /// Both pictures of a movie of two eyes (`WriterSettings::eyes`): the left and the right one.
    fn append_eyes(&mut self, n: i64, left: PixelBuffer, right: PixelBuffer) -> Result<()> {
        let _ = (left, right);
        bail!("this movie has one picture a frame: frame {n} has two")
    }
    /// A picture as it is coded, of a writer that copies (`WriterSettings::copies`): in the order in which they are decoded.
    fn append_packet(&mut self, p: Packet) -> Result<()> {
        bail!("this movie is encoded: frame {} cannot be copied into it", p.frame)
    }
    /// All frames of this pass were appended. Of two passes: the frames (from, until) that have to be appended once more. None: that was all.
    fn next_pass(&mut self) -> Result<Option<Vec<(i64, i64)>>> {
        Ok(None)
    }
    /// The Mac is about to sleep: when this returns nothing that was appended is in an encoder of the hardware. What comes afterwards goes on behind it.
    fn rest(&mut self) -> Result<()> {
        Ok(())
    }
    /// Interleaved f32 at audio_rate, of the first audio stream.
    fn append_audio(&mut self, samples: &[f32]) -> Result<()> {
        self.append_stream(0, samples)
    }
    /// The same of one of the audio streams.
    fn append_stream(&mut self, stream: usize, samples: &[f32]) -> Result<()>;
    /// Content light level (MaxCLL, MaxFALL) measured on the pictures of an HDR10 movie: takes the place of the settings' values.
    fn set_light(&mut self, max_cll: f32, max_fall: f32) -> Result<()>;
    /// Flushes and finalizes; returns file size.
    fn finish(self: Box<Self>) -> Result<u64> {
        Ok(self.finish_named()?.0)
    }
    /// Flushes and finalizes; returns file size and the name the movie got.
    fn finish_named(self: Box<Self>) -> Result<(u64, std::path::PathBuf)>;
    /// The same, and what is to be said of what was written: what was added, left out or is called otherwise.
    fn finish_told(self: Box<Self>) -> Result<(u64, std::path::PathBuf, Vec<String>)> {
        self.finish_named().map(|m| (m.0, m.1, vec![]))
    }
    /// Of a recording (`WriterSettings::keeps`): the name that it got, and what went wrong before its end, where something did.
    fn finish_kept(self: Box<Self>) -> Result<(std::path::PathBuf, Option<AnyError>)> {
        self.finish_named().map(|m| (m.1, None))
    }
    fn cancel(self: Box<Self>);
}

// ------------------------------------------------------------------ entry points (bodies in imp.rs)
pub mod adapters;
mod imp;
pub mod ofx;
pub mod pressure;
pub mod video_out;
pub mod allowed;
pub mod web;
/// Sound that is being conformed in the background, and how far it is (0..1).
pub fn conforming() -> Vec<(std::path::PathBuf, f32)> {
    imp::conforming()
}
/// Content id of a file that survives renames and moves (`MediaInfo::fingerprint`), without probing it.
pub fn fingerprint(path: &Path) -> Result<u64> {
    Ok(pn_demux::fingerprint(&pn_demux::Reader::open(path)?))
}
pub use imp::ident::{Stamp, There};
/// What lies under a path now: its number, size, time and ends. Whatever keeps something of a file asks this, or the facts of an item that were
/// compared with it (`there`).
pub fn stamp(path: &Path) -> Result<Stamp> {
    imp::ident::stamp(path)
}
/// The same of pictures. Of a sequence it is another one when any of them is (its ends are not read).
pub fn stamp_as(path: &Path, how: Pictures) -> Result<Stamp> {
    match how {
        Pictures::Run { first, frames, .. } => imp::ident::stamp_run(path, first, frames),
        _ => imp::ident::stamp(path),
    }
}
/// What the pictures of a sequence were: as it was imported, or where that is not known as they were at the first look of this session.
pub fn remembered(path: &Path, was: &MediaInfo) -> pn_model::Members {
    imp::ident::remembered(path, was)
}
/// Whether the pictures with the numbers of a sequence that lie around `path` are those that were imported; None: nothing is remembered of them.
pub fn same_members(path: &Path, was: &MediaInfo) -> Option<bool> {
    imp::ident::same_members(path, was)
}
/// Pictures of a sequence that have another shape than the sequence has, by their place, with their sizes. Opens nothing.
pub fn other_shapes(path: &Path, info: &MediaInfo) -> Vec<(i64, (u32, u32))> {
    imp::other_shapes(path, info)
}
/// Pictures that are numbered on before or behind a sequence and were not there when it was imported.
pub fn new_beside(path: &Path, was: &MediaInfo) -> Vec<std::path::PathBuf> {
    imp::new_beside(path, was)
}
/// What lies under `path`, of which `was` was imported. Without `closely` the ends are read only of files that were touched since a look at them.
pub fn there(path: &Path, was: &MediaInfo, d: &Decode, closely: bool, read: &dyn Fn(&Path) -> Result<MediaInfo>) -> There {
    imp::ident::there(path, was, d, closely, read)
}
/// What the ends of a file hold, as `MediaInfo::fingerprint`; 0: it cannot be read. Read once for what the folder says of it.
pub fn ends(path: &Path) -> u64 {
    imp::ident::alone(path).map_or(0, |s| s.ends)
}
/// What the folder says of a file, as a number that changes with everything that is done to it: for long lists, of which nothing is read.
pub fn mark(path: &Path) -> Option<u64> {
    Some(mark_of(&std::fs::metadata(path).ok()?))
}
pub fn mark_of(m: &std::fs::Metadata) -> u64 {
    imp::ident::mark(m)
}
/// Whether what lies under `path` now (`now`) is the recording of which `was` is known and to which more was written since (media-growing), also where its
/// writer put other sizes and times into its header: what was there is there, it is of the same kind, and it is not shorter.
pub fn went_on(path: &Path, was: &MediaInfo, now: &MediaInfo) -> bool {
    imp::ident::went_on(path, was, now)
}
/// What a file holds by now that is written to within its size (room that was taken before it was needed). None: it cannot be read.
pub fn filled(path: &Path, d: &Decode, read: &dyn Fn(&Path) -> Result<MediaInfo>) -> Option<MediaInfo> {
    imp::ident::filled(path, d, read)
}
/// How long the pictures of a file are, read once for every time that the folder says something else. None: it has none that can be read.
pub fn lasts(path: &Path) -> Option<Time> {
    filled(path, &Decode::default(), &|p| probe(p))?.video.first().map(|v| v.duration)
}
/// Remembers something of what a file that is being written holds, for `went_on`.
pub fn mark_growing(path: &Path, i: &mut MediaInfo) {
    imp::ident::mark_growing(path, i)
}
/// The facts are those of the file that lies there now. What was made of a file is kept under their stamp only if this holds afterwards.
pub fn still(path: &Path, info: &MediaInfo) -> bool {
    imp::ident::still(path, info)
}
/// A key of `MediaInfo::meta`: why the pictures of a file are not shown exactly as they were recorded ("dual prime": `imp/mpeg2.rs`).
pub const NOT_EXACT: &str = "video.not_exact";
/// Probe any supported file (movies through pn-demux, stills, image sequences "shot.%04d.exr" / first frame, audio files), with AVFoundation as fallback for exotic containers.
pub fn probe(path: &Path) -> Result<MediaInfo> {
    imp::probe_as(path, &Decode::default())
}
/// `probe` of a file that is read in a certain way.
pub fn probe_as(path: &Path, d: &Decode) -> Result<MediaInfo> {
    imp::probe_as(path, d)
}
/// Who decodes a codec on this Mac.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct DecoderInfo {
    pub codec: &'static str,
    pub fourcc: String,
    /// hardware, system, extension, Pounce or none.
    pub by: &'static str,
    /// The media extension that is active for it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extension: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}
pub fn decoders() -> Vec<DecoderInfo> {
    imp::decoders()
}
/// The media extension that decodes a codec on this Mac (`VideoStream::codec` and its `fourcc`); None: the system's own decoders, or Pounce's.
pub fn decoder_extension(codec: &str, fourcc: &str) -> Option<String> {
    imp::decoder_extension(codec, fourcc)
}
/// Who makes pictures of the RAW of a format on this Mac: a RAW processor of macOS (VideoToolbox, macOS 15), which a media extension of the camera's
/// maker brings, or the system's own.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ProcessorInfo {
    pub format: &'static str,
    pub fourcc: String,
    /// extension, off (one is installed and switched off), system or none.
    pub by: &'static str,
    /// The media extension that is active for it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extension: String,
    /// Pounce develops it itself.
    pub pounce: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}
pub fn processors() -> Vec<ProcessorInfo> {
    imp::processors::list()
}
pub use imp::processors::{Parameter as ProcessorParameter, WHERE_FROM as PROCESSOR_FROM};
/// The RAW processor of macOS for a movie of a sensor, as it is now.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Processing {
    /// extension or system.
    pub by: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extension: String,
    /// The colour space of what it makes, and why.
    pub space: String,
    pub space_reason: String,
    pub parameters: Vec<ProcessorParameter>,
}
/// Who processes the RAW of a codec, by `VideoStream::fourcc`: (extension, off, system or none; the extension). Asked of the system once a process.
pub fn processor_of_codec(fourcc: &str) -> (&'static str, String) {
    let code = fourcc.as_bytes().try_into().map_or(0, |b: [u8; 4]| u32::from_be_bytes(b));
    let w = imp::processors::who_of(code);
    (w.by(), if let imp::processors::Who::Extension(e) = &w { e.clone() } else { String::new() })
}
/// The RAW processor of macOS for the movie of a sensor in a file: who it is, its settings and what it makes. An error where there is none, which says
/// where one comes from.
pub fn processing(path: &Path) -> Result<Processing> {
    imp::processing(path)
}
/// Chapters and subtitle streams of a movie.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub chapters: Vec<(Time, String)>,
    pub streams: Vec<pn_demux::texts::TextStream>,
}
pub fn words(path: &Path) -> Result<Words> {
    let c = pn_demux::open(path)?;
    Ok(Words { chapters: pn_demux::texts::chapters(&c), streams: pn_demux::texts::streams(&c) })
}
/// Text of a subtitle stream: from, to, what, on the media clock.
pub fn cues(path: &Path, stream: u32) -> Result<Vec<(Time, Time, String)>> {
    let c = pn_demux::open(path)?;
    let all = pn_demux::texts::streams(&c);
    let s = all.get(stream as usize).with_context(|| format!("{} has {} subtitle streams, not {}", path.display(), all.len(), stream as u64 + 1))?;
    Ok(pn_demux::texts::cues(&c, s)?.into_iter().map(|q| (q.at, q.end, q.text)).collect())
}
/// Further files of the recording that a file begins: later pieces, and sound beside the picture. They are read with it (`MediaInfo::meta`
/// "segments", "sound_files").
pub fn others(path: &Path) -> Vec<std::path::PathBuf> {
    pn_demux::spans::spans(path).files().into_iter().filter(|p| p != path).collect()
}
/// Pictures that an animation (Lottie) shows and that lie beside its file: they are read with it. And those that are not there, as it calls them.
pub fn pictures_beside(path: &Path) -> (Vec<std::path::PathBuf>, Vec<String>) {
    imp::pictures_beside(path)
}
/// Numbered pictures: the runs among files, and the first picture of the run that one belongs to.
pub use imp::{run_of, runs};
pub use imp::{CryptoLayer, Cryptomatte, cryptomatte};
/// Samples at their depths in every pixel (comp-deep).
pub use pn_image::exr::Deep as DeepPicture;
/// The first deep part of an OpenEXR file of deep scan lines.
pub fn deep(path: &Path) -> Result<DeepPicture> {
    imp::deep(path)
}
/// A file of one deep part of scan lines (`packed`: ZIPS).
pub fn encode_deep(d: &DeepPicture, packed: bool) -> Vec<u8> {
    imp::encode_deep(d, packed)
}
/// How a deep picture is written: packed, in tiles, with the primaries of its light, at a place of a larger display window.
pub use pn_image::exr::DeepOut;
/// A file of one deep part as `how` says.
pub fn encode_deep_as(d: &DeepPicture, how: &DeepOut) -> Vec<u8> {
    pn_image::exr::write_deep_as(d, how, &imp::exr_zlib)
}
/// Layers of a Photoshop document that have pixels, from the lowest up; empty for other files. The k-th is part k + 1 (`Decode::part`).
pub fn layers(path: &Path) -> Result<Vec<LayerInfo>> {
    imp::layers(path)
}
/// A Photoshop document in grey whose pictures are drawn by the tone curve of its profile (since format 6 of projects): only its beginning is read.
pub fn grey_by_profile(path: &Path) -> bool {
    imp::layers::grey_by_profile(path)
}
/// The same, with the mode and opacity that each has as a layer of a timeline, and what it keeps and loses: every layer is read for it.
pub fn layers_kept(path: &Path) -> Result<Vec<LayerInfo>> {
    imp::layers_kept(path)
}
/// Of a picture of `w` x `h` of a Photoshop document, its layers as a timeline puts them over each other: for each of them the pixels marked by `d` > `far` in
/// which it shows, the largest `d` there and the pixels in which it shows at all; and the marked pixels in which none shows.
pub fn layers_blame(path: &Path, w: u32, h: u32, d: &[f32], far: f32) -> Result<(Vec<(u32, f32, u32)>, u32)> {
    imp::layers::blame(path, w, h, d, far)
}
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct LayerInfo {
    pub name: String,
    pub groups: Vec<String>,
    pub visible: bool,
    /// Per cent.
    pub opacity: f32,
    /// As Photoshop calls it: "norm", "mul ", "scrn", ...
    pub blend: String,
    /// OpenEXR: the channels it is of, how they are packed, and whether it is deep (which is not read).
    pub channels: Vec<String>,
    pub compression: String,
    pub deep: bool,
    /// Photoshop: drawn only where the layer below is; what lies over it in its group changes its colours; the modes of groups that are mixed by themselves.
    #[serde(skip)]
    pub clipped: bool,
    #[serde(skip)]
    pub adjusted: bool,
    #[serde(skip)]
    pub isolated: Vec<String>,
    /// Photoshop: what of the document a layer of a timeline keeps of it, and what it does not, in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
}
/// Why the pictures of a file cannot be decoded on this Mac, as a decoder says it of the first one. None: they can be, or it is another matter than
/// decoders. What every Mac decodes (H.264 and HEVC of 4:2:0, ProRes) is not asked for. A file whose pictures are not read at all, and that opens with
/// its sound alone, says so too.
pub fn undecoded(path: &Path, info: &MediaInfo, decode: Decode) -> Option<String> {
    if info.video.is_empty() {
        return info.meta.get(imp::UNREAD).cloned();
    }
    let v = info.video.first()?;
    let sure = match v.codec.as_str() {
        "h264" => v.bit_depth <= 8 && v.chroma == 420 && !v.interlaced,
        "hevc" => v.bit_depth <= 10 && v.chroma == 420,
        c => c.starts_with("prores") && !c.contains("raw") || c == "image",
    };
    if sure || info.is_still() || v.frames < 1 {
        return None;
    }
    let e = open_video(path, 0, OpenOptions { downscale: 0, decode, ..Default::default() }).and_then(|s| s.get(0)).err()?;
    // (a format that has a place for a decoder says what it is and what to bring instead)
    let named = || adapters::slot(&v.codec).map(|s| s.missing(file_name(&path.to_string_lossy())));
    (MediaError::of(&e) == Some(Fault::Decoder)).then(|| named().unwrap_or_else(|| format!("{e:#}")))
}
/// A codec of sound that nothing here decodes, in words: what it is, and what to bring instead. None: it is decoded, or it is another matter.
pub fn unheard_of(codec: &str) -> Option<String> {
    let name = match codec {
        "dts" => "DTS",
        "truehd" => "Dolby TrueHD",
        "ac4" => "AC-4",
        _ => return None,
    };
    Some(format!("sound in {name}, for which there is no decoder: make WAV or FLAC of it, of all its channels, where there is one, and import that file"))
}
/// Why the pictures of a file are not shown exactly as they were recorded, and what helps. None: they are.
pub fn not_exact(i: &MediaInfo) -> Option<&'static str> {
    i.meta.contains_key(NOT_EXACT).then_some("MPEG-2 in fields that macOS does not read exactly (dual prime): small squares of its pictures may look a little different. Where that counts, make ProRes of it with another program, and import that file")
}
/// Can this Mac develop RAW photographs of a camera ("NIKON Z f", "ILCE-7RM5")?
pub fn develops(model: &str) -> bool {
    imp::develops(model)
}
/// The files behind a path: all pictures of a sequence (gaps left out), else the file itself.
pub fn files_of(path: &Path, d: &Decode) -> Result<Vec<std::path::PathBuf>> {
    imp::files_of(path, d)
}
/// The file of every picture of a sequence, by its index: where one is missing it is the one before it (as the decoder shows it), else the file itself.
pub fn pictures_of(path: &Path, d: &Decode) -> Result<Vec<std::path::PathBuf>> {
    imp::pictures_of(path, d)
}
/// A still, or a picture of a sequence, by its name.
pub fn is_image(path: &Path) -> bool {
    imp::is_image(path)
}
/// A picture of a format of film and effects (EXR, DPX): numbered ones are a sequence unless somebody says otherwise.
pub fn is_film(path: &Path) -> bool {
    imp::is_film(path)
}
/// Width and height of a picture file; None = it is none that can be read.
pub fn picture_size(path: &Path) -> Option<(u32, u32)> {
    imp::picture_size(path)
}
/// The camera that recorded a file ("Sony ILCE-7RM5"), or recorded the one that a sidecar belongs to: such a file is the only one of its kind and
/// is never replaced. A link is not what it points to. None: a program made it, or it does not say.
pub fn recorded_by(path: &Path) -> Option<String> {
    const MEDIA: &[&str] = &[
        "mov", "mp4", "m4v", "mxf", "mts", "m2ts", "avi", "mkv", "insv", "braw", "r3d", "nev", "crm", "ari", "arx", "jpg", "jpeg", "heic", "hif", "dng", "nef", "arw", "cr2", "cr3", "raf", "rw2", "orf",
    ];
    const BESIDE: &[&str] = &["srt", "xml", "lrf", "lrv", "thm", "xmp", "wav"];
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let of = |f: &Path| {
        let i = probe(f).ok()?;
        // a photo that was exported says what it was taken with, and that it was made here
        if i.is_still() && i.meta.get("encoder").is_some_and(|e| e == "Pounce") {
            return None;
        }
        let what: Vec<&str> = ["camera.make", "camera.model"].iter().filter_map(|k| i.meta.get(*k)).map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        (!what.is_empty()).then(|| what.join(" "))
    };
    let ext = file_ext(&path.to_string_lossy());
    if MEDIA.contains(&ext.as_str()) {
        return of(path);
    }
    if !BESIDE.contains(&ext.as_str()) {
        return None;
    }
    // a sidecar that was written here says no more than the project does
    if ext == "xmp" && pn_base::bounded::head(path, 4 << 10).is_ok_and(|b| String::from_utf8_lossy(&b).contains("x:xmptk=\"Pounce\"")) {
        return None;
    }
    // what Sony cameras write beside a clip says so itself, wherever it was copied to
    if ext == "xml" {
        let b = pn_base::bounded::head(path, 16 << 10).unwrap_or_default();
        let t = String::from_utf8_lossy(&b);
        if t.contains("NonRealTimeMeta") {
            let of = |k: &str| t.split_once(&format!("{k}=\"")).and_then(|x| x.1.split('"').next()).filter(|x| !x.is_empty() && x.len() < 60).map(str::to_string);
            let who: Vec<String> = [of("manufacturer"), of("modelName")].into_iter().flatten().collect();
            return Some(if who.is_empty() { "a camera".into() } else { who.join(" ") });
        }
    }
    let stem = file_stem(&path.to_string_lossy()).to_lowercase();
    // C0014M01.XML is of C0014.MP4
    let belongs = |clip: &str| stem == clip || stem.strip_prefix(clip).is_some_and(|r| r.len() == 3 && r.starts_with('m') && r[1..].bytes().all(|b| b.is_ascii_digit()));
    let beside = std::fs::read_dir(path.parent()?).ok()?.flatten().map(|e| e.path()).filter(|p| {
        let s = p.to_string_lossy();
        p != path && belongs(&file_stem(&s).to_lowercase()) && MEDIA.contains(&file_ext(&s).as_str())
    });
    beside.take(8).find_map(|f| of(&f))
}
/// Start the system's decoders and compile shaders in the background, so that the first clip opens as fast as later ones. Call at launch.
pub fn warm_up() {
    imp::warm_up()
}
/// The Mac is hot or saves energy: nothing is made only in case it is needed.
pub fn strained() -> bool {
    imp::power::strained()
}
/// Let go of every file under a path (a volume that is to be ejected): handles are closed and read-ahead and conforming of sound stop. Returns
/// the files that are still being read; sources stay usable and open their file again when a frame is wanted.
pub fn release(under: &Path) -> Vec<std::path::PathBuf> {
    imp::release(under)
}
/// Opened sources are shared: the same (path, stream, options) returns the same object while alive.
pub fn open_video(path: &Path, stream: u32, o: OpenOptions) -> Result<Arc<dyn VideoSource>> {
    let v = imp::open_video(path, stream, o).map_err(|e| explained(path, o.decode.pictures, e))?;
    if let (Some(p), 0) = (path.to_str(), stream) {
        let i = v.info();
        let own = Turned { rotation: i.rotation, mirrored: i.mirrored, width: i.width, height: i.height };
        // (the lock of reading ends here: opening the same file again writes nothing)
        let known = TURNED.read().get(p).copied();
        if known != Some(own) {
            TURNED.write().insert(p.into(), own);
        }
    }
    Ok(v)
}
/// Throws away what is kept of the sound of a file (samples and peaks, every stream and rate): the next that opens it makes it anew, in the
/// background. Who has it open keeps reading what there was. How many entries there were.
pub fn forget_sound(path: &Path) -> Result<usize> {
    imp::forget_audio(path).map_err(|e| explained(path, Pictures::Auto, e))
}
/// How the pictures of a file lie in it, as it says itself.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Turned {
    /// Degrees clockwise, after they are mirrored.
    pub rotation: u16,
    pub mirrored: bool,
    /// Of the upright picture.
    pub width: u32,
    pub height: u32,
}
static TURNED: parking_lot::RwLock<std::collections::BTreeMap<String, Turned>> = parking_lot::RwLock::new(std::collections::BTreeMap::new());
/// Of a file that was opened: one that stands in for another (a proxy) need not lie as that one does. Never reads the disk.
pub fn turned(path: &str) -> Option<Turned> {
    TURNED.read().get(path).copied()
}
pub fn open_audio(path: &Path, stream: u32, rate: u32) -> Result<Arc<dyn AudioAsset>> {
    imp::open_audio(path, stream, rate).map_err(|e| explained(path, Pictures::Auto, e))
}
/// Poster/filmstrip frame scaled to fit max_w×max_h (fast path: nearest keyframe unless exact), upright, raw camera code values converted only YCbCr->RGB (grading is the renderer's job). BGRA8 bytes.
pub fn thumbnail(path: &Path, stream: u32, t: Time, max_w: u32, max_h: u32, exact: bool) -> Result<(u32, u32, Vec<u8>)> {
    imp::thumbnail(path, stream, t, max_w, max_h, exact, &Decode::default())
}
/// `thumbnail` of a file that is read in a certain way.
pub fn thumbnail_as(path: &Path, stream: u32, t: Time, max_w: u32, max_h: u32, exact: bool, d: &Decode) -> Result<(u32, u32, Vec<u8>)> {
    imp::thumbnail(path, stream, t, max_w, max_h, exact, d)
}
/// How far in time a small picture that is not `exact` is from the one that is asked for.
pub fn key_frame_off(path: &Path, stream: u32, t: Time) -> Result<Time> {
    imp::key_frame_off(path, stream, t)
}
/// The decoded picture behind `thumbnail` (nearest keyframe unless exact), full size and untouched, as the renderer takes it. Movies only.
pub fn poster(path: &Path, stream: u32, t: Time, exact: bool) -> Result<FrameRef> {
    imp::poster(path, stream, t, exact).map_err(|e| explained(path, Pictures::Auto, e))
}
pub fn load_image(path: &Path) -> Result<Image> {
    imp::load_image(path).map_err(|e| explained(path, Pictures::One, e))
}
/// A picture in memory, its values as they are stored (pictures on surfaces).
pub fn stored_image(data: &[u8], most: usize) -> Result<Image> {
    imp::stored_image(data, most)
}
pub fn save_image(path: &Path, img: &Image, f: ImageFormat, quality: f32) -> Result<()> {
    imp::save_image(path, img, f, quality)
}
/// What a picture that is written says of itself.
#[derive(Clone, Debug, Default)]
pub struct Said {
    /// The file whose camera, exposure, lens and date it has.
    pub from: Option<std::path::PathBuf>,
    /// Where that was taken goes along.
    pub place: bool,
    /// Where it was taken as it was told, latitude and longitude in degrees, in place of what the file says.
    pub at: Option<[f64; 2]>,
    pub title: String,
    pub caption: String,
    pub artist: String,
    pub copyright: String,
    pub keywords: Vec<String>,
    pub rating: Option<i8>,
}
/// A picture file in memory that says something of itself (JPEG, HEIC, TIFF, PNG). It is the last that is done with the picture: that goes while its file is made.
/// `gain`: what lies above white in it (JPEG and HEIC).
pub fn encode_said(img: Image, f: ImageFormat, quality: f32, said: Option<&Said>, gain: Option<&Gain>) -> Result<Vec<u8>> {
    imp::encode_said(img, f, quality, said, gain)
}
pub use imp::{Bytes, Gain, Rows};
/// A picture as AVIF, ten bits deep, by an encoder of the processor. Its space is one that a file can name (sRGB, Display P3, PQ, HLG).
pub fn encode_avif(img: &Image, quality: f32) -> Result<Vec<u8>> {
    imp::encode_avif(img, quality)
}
/// What develops camera RAW keeps less memory for the next photo: a program says so before it does anything else.
pub use imp::sparing;
/// Engines of camera RAW that were kept for the same photo to be developed once more go.
pub fn forget_engines() {
    imp::forget_engines()
}
/// Reduction of camera RAW (`Develop::reduce`) that is none: the picture that its camera made of it and stored, in sRGB, instead of one that is developed.
pub const AS_SHOWN: u8 = u8::MAX;
/// The same as large as a window, where there is one: it takes several times as long to read.
pub const AS_SHOWN_LARGE: u8 = u8::MAX - 1;
/// Both as light of a scene, in DaVinci Intermediate: Pounce's rendering shows that picture again.
pub const AS_LIGHT: u8 = u8::MAX - 2;
pub const AS_LIGHT_LARGE: u8 = u8::MAX - 3;
/// From here on a reduction is none: something stands in for the photo.
pub const STANDS_IN: u8 = AS_LIGHT_LARGE;
/// What a photograph shows, as fast as the file allows: of camera RAW the preview that the camera stored. No side is longer than `max`.
pub fn preview(path: &Path, max: u32) -> Result<Image> {
    imp::preview(path, max)
}
/// Pictures in the colours of an ICC profile, and how these look.
pub use imp::{darkest, from_profile, paler, to_profile};
/// When a photo was taken ("2026:09:03 06:45:12"), without all the rest that its file says.
pub fn taken(path: &Path) -> Option<String> {
    imp::taken(path)
}
/// By its name: a photo of camera RAW.
pub fn is_raw_photo(path: &Path) -> bool {
    imp::is_raw_photo(path)
}
/// `preview` for a small picture among many, where nothing is measured: quicker, and not always of the same one of its stored pictures.
pub fn small_preview(path: &Path, max: u32) -> Result<Image> {
    imp::small_preview(path, max)
}
/// What a photograph saw in linear light, and a photograph that is made of such light.
pub use imp::{Dng, Light, MERGED, at_a_glance, dng, dng_to, light};
/// The focal length of a photograph in lengths of its longer side, as its file says it.
pub use imp::focal;
/// What stands in a picture file of what people say of it (rating, label, keywords, title, ...), as a packet of XMP: what is there as EXIF or IPTC is in it too.
pub fn xmp(path: &Path) -> Result<Vec<u8>> {
    imp::xmp(path)
}
/// How the stored pixels of a picture lie in what is seen of it (EXIF, 1 to 8).
pub fn orientation(path: &Path) -> Result<u8> {
    imp::orientation(path)
}
/// What a picture file says of itself: "camera.model", "date", "rating", "keywords", "gps", ...
pub fn says(path: &Path) -> Result<std::collections::BTreeMap<String, String>> {
    imp::says(path)
}
/// Encode to memory (MCP frames): Jpeg/Png8 only.
/// A picture as a codestream of JPEG 2000, without loss: 8, 10, 12 or 16 bits a sample (0: 12).
pub fn encode_j2c(img: &Image, alpha: bool, bits: u8) -> Result<Vec<u8>> {
    imp::encode_j2c(img, alpha, bits, false)
}
/// The same in HTJ2K.
pub fn encode_htj2k(img: &Image, alpha: bool, bits: u8) -> Result<Vec<u8>> {
    imp::encode_j2c(img, alpha, bits, true)
}
pub fn encode_image(img: &Image, f: ImageFormat, quality: f32) -> Result<Vec<u8>> {
    imp::encode_image(img, f, quality)
}
/// Film that was spread over the fields of a recording of 29.97, by the fields that repeat (a second of it in three places is decoded).
pub fn find_pulldown(path: &Path, stream: u32, top_first: bool, d: Decode) -> Result<Option<pn_model::decode::Pulldown>> {
    imp::find_pulldown(path, stream, top_first, d)
}
/// Writes a timecode (frames since 00:00:00:00) and its rate into a picture that was encoded: DPX and OpenEXR have a place for it, others stay as they are.
pub fn stamp_timecode(picture: &mut Vec<u8>, f: ImageFormat, frame: i64, rate: FrameRate, drop: bool) {
    imp::stamp_timecode(picture, f, frame, rate, drop)
}
/// How an OpenEXR file is packed.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExrCompression {
    #[default]
    Zip,
    Zips,
    Piz,
    Rle,
    None,
    /// With a loss that is not seen.
    Dwaa,
    Dwab,
}
impl ExrCompression {
    pub(crate) fn of(self) -> pn_image::exr::Compression {
        use pn_image::exr::Compression as C;
        match self {
            ExrCompression::Zip => C::Zip,
            ExrCompression::Zips => C::Zips,
            ExrCompression::Piz => C::Piz,
            ExrCompression::Rle => C::Rle,
            ExrCompression::None => C::None,
            ExrCompression::Dwaa => C::Dwaa,
            ExrCompression::Dwab => C::Dwab,
        }
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Exr {
    pub compression: ExrCompression,
    /// 32 bits a value in place of 16.
    pub float: bool,
}
/// An OpenEXR file; `alpha`: with a channel of transparency also where everything is opaque.
pub fn encode_exr(img: &Image, alpha: bool, how: Exr) -> Result<Vec<u8>> {
    imp::encode_exr(img, alpha, how)
}
/// `encode_image` with a channel of transparency also where everything is opaque: pictures of a sequence are all laid out alike.
pub fn encode_image_with_alpha(img: &Image, f: ImageFormat, quality: f32) -> Result<Vec<u8>> {
    imp::encode_image_with_alpha(img, f, quality)
}
/// The profile that a picture of this space is written with; none for log and HDR.
pub fn icc_profile(id: &str) -> Option<Vec<u8>> {
    imp::icc_profile(id)
}
/// A zlib stream.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    imp::zlib(data)
}
/// The movie that an HLS (.m3u8, as `create_writer` writes it) is, in one file that is gone with it.
pub use imp::WholeHls;
/// What a movie of closed captions cannot be, in words.
pub fn captions_problem(ext: &str, s: &WriterSettings) -> Option<String> {
    imp::captions_problem(ext, s)
}
/// What a movie file of an extension does not hold of these settings, in words.
pub fn container_problem(ext: &str, s: &WriterSettings) -> Option<String> {
    imp::container_problem(ext, s)
}
pub fn create_writer(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    imp::create_writer(path, s)
}
/// Subtitles of packages, with their look.
pub use pn_dcp::subtitle as captions;
pub use pn_dcp::dcp::MARKERS;
pub use pn_dcp::font;
/// What a movie says of how it was made.
pub use pn_demux::credentials;
pub use pn_demux::flight;
pub mod moving_photo;
/// Encrypted packages and what opens them.
pub use pn_dcp::{Id as CinemaId, crypt::ContentKey, kdm, sign::Signer};
/// Who signs an encrypted package, and where its keys go when it is whole: what the first says, keys must be kept, or there is no package. Where they are
/// had again: the keys of a package to supplement, by its playlist.
pub struct Vault {
    pub signer: Signer,
    #[allow(clippy::type_complexity)]
    pub keep: Box<dyn Fn(CinemaId, &str, &[ContentKey]) -> Result<()> + Send + Sync>,
    #[allow(clippy::type_complexity)]
    pub keys_of: Box<dyn Fn(CinemaId) -> Result<Vec<ContentKey>> + Send + Sync>,
}
/// The package in this folder has pictures or sound that open with keys alone.
pub fn dcp_encrypted(dir: &std::path::Path) -> bool {
    pn_dcp::dcp::read(dir).is_ok_and(|reels| reels.iter().any(|r| r.picture_key.is_some() || r.sound_key.is_some()))
}
impl PartialEq for Vault {
    fn eq(&self, o: &Vault) -> bool {
        self.signer == o.signer
    }
}
impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Vault")
    }
}
/// Documents of packages for stores, and the master that they are made of.
pub use pn_dcp::store;
pub use pn_dcp::imf::{Contents as Master, contents as master};
pub use pn_dcp::track::text_of as timed_text;
/// What a D-Cinema Package holds beside its pictures and sound (`pn_dcp`): pictures of X'Y'Z' in JPEG 2000 of the cinema profile of their
/// size, 5.1 sound of 24 bits at 48 kHz (a mix of two channels in L and R), subtitles with their font.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DcpPackage {
    pub interop: bool,
    /// ContentKind (ST 429-7): feature, trailer, short, test …
    pub kind: String,
    /// ContentTitleText.
    pub title: String,
    /// Of the sound and the subtitles (RFC 5646).
    pub language: String,
    /// Frames of the composition, and of a reel (0: one reel).
    pub frames: i64,
    pub reel_frames: i64,
    /// The font file of the subtitles, or the font itself.
    pub font: Option<std::path::PathBuf>,
    #[serde(skip)]
    pub font_data: Option<std::sync::Arc<Vec<u8>>>,
    /// The subtitles with their look, in frames of the composition; none: those of the settings, plain.
    #[serde(skip)]
    pub cues: Vec<captions::Cue>,
    /// Markers of the composition (ST 429-7), in frames from its beginning.
    pub markers: Vec<(String, i64)>,
    /// A supplemental package: the folder of the package whose pictures it refers to.
    pub base: Option<std::path::PathBuf>,
    /// The package opens with a key delivery message alone.
    #[serde(skip)]
    pub vault: Option<std::sync::Arc<Vault>>,
}
impl DcpPackage {
    /// Frames of every reel.
    pub fn reels(&self) -> Vec<i64> {
        // (a reel lasts a second at least, ST 429-7 9.2: what is left over of less than that, at 60 frames a second, the most there are, belongs to the last one)
        const SECOND: i64 = 60;
        let per = if self.reel_frames > 0 { self.reel_frames } else { self.frames.max(1) };
        let mut v = vec![];
        let mut left = self.frames.max(1);
        while left > 0 {
            let all = left.min(per);
            let n = if left - all < SECOND { left } else { all };
            v.push(n);
            left -= n;
        }
        v
    }
}
/// What an interoperable master holds beside its pictures and sound (`pn_dcp::imf`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ImfPackage {
    /// ContentKind (ST 2067-3): feature, episode, trailer …
    pub kind: String,
    pub title: String,
    /// Of the sound and the subtitles (RFC 5646).
    pub language: String,
    /// Frames of the composition.
    pub frames: i64,
    /// The subtitles with their look, in frames of the composition; none: those of the settings, plain.
    #[serde(skip)]
    pub cues: Vec<captions::Cue>,
    /// A supplemental package: the folder of the package whose pictures it plays.
    pub base: Option<std::path::PathBuf>,
}
/// What is wrong with a package that is there, a DCP or an IMF master: its documents against its files (sizes, digests, ids, durations), and of a
/// master its descriptors and the rules of its application. `others`: the packages that it supplements. None: the folder is no package.
pub fn package_findings(dir: &Path, others: &[std::path::PathBuf], on: &mut dyn FnMut(u64, u64) -> bool) -> Option<(&'static str, Vec<String>)> {
    imp::package_findings(dir, others, on)
}
/// What an interoperable master of these settings cannot be, in words; `colours`: the movie's tags are in the settings.
pub fn imf_problem(s: &WriterSettings, colours: bool) -> Option<String> {
    imp::imf_problem(s, colours)
}
/// What a package of these settings cannot be, in words.
pub fn dcp_problem(s: &WriterSettings) -> Option<String> {
    imp::dcp_problem(s)
}
/// Bytes of a frame of VC-3, which all have as many. None: another codec.
pub fn vc3_frame_bytes(c: VideoCodec, w: u32, h: u32) -> Option<usize> {
    imp::vc3_frame_bytes(c, w, h)
}
/// The files of sound that lie beside the pictures of OP-Atom in `path`: that of stream `n`, from 1.
pub fn atom_sound(path: &Path, n: usize) -> std::path::PathBuf {
    imp::atom_sound(path, n)
}
/// What a file or a package of these settings does otherwise, adds or leaves out (RDD 52 beside the standards), in words.
pub fn dcp_notes(s: &WriterSettings) -> Vec<String> {
    imp::dcp_notes(s)
}
pub fn write_wav(path: &Path, rate: u32, channels: u32, bits: u32, samples: &[f32]) -> Result<()> {
    imp::write_wav(path, rate, channels, bits, samples)
}

/// How long a frame is tried again before it is not available (the system's decoders fail at times).
pub fn patience() -> std::time::Duration {
    #[cfg(debug_assertions)]
    if let Some(d) = inject::patience() {
        return d;
    }
    std::time::Duration::from_secs(10)
}
/// Failures of the system's decoders on demand, for tests (not in release builds).
#[cfg(debug_assertions)]
#[doc(hidden)]
pub mod inject {
    use std::path::Path;
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
    use std::sync::{Mutex, RwLock};
    use std::time::{Duration, Instant};
    /// For a file and a sample in decoding order (None: a decoder is made): the status that the system gives.
    pub type Rule = Box<dyn Fn(&Path, Option<u32>) -> Option<i32> + Send + Sync>;
    static RULES: RwLock<(Vec<(u64, Rule)>, u64, Option<Duration>)> = RwLock::new((Vec::new(), 0, None));
    /// As long as it lives.
    pub struct Injected(u64);
    pub fn rule(r: impl Fn(&Path, Option<u32>) -> Option<i32> + Send + Sync + 'static) -> Injected {
        let mut g = RULES.write().unwrap_or_else(|e| e.into_inner());
        g.1 += 1;
        let id = g.1;
        g.0.push((id, Box::new(r)));
        Injected(id)
    }
    impl Drop for Injected {
        fn drop(&mut self) {
            RULES.write().unwrap_or_else(|e| e.into_inner()).0.retain(|r| r.0 != self.0)
        }
    }
    /// Codecs that this Mac has no hardware for, as one that lacks it.
    static WITHOUT: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// As long as it lives.
    pub struct Without(String);
    pub fn without_hardware(codec: &str) -> Without {
        WITHOUT.lock().unwrap_or_else(|e| e.into_inner()).push(codec.into());
        Without(codec.into())
    }
    impl Drop for Without {
        fn drop(&mut self) {
            let mut g = WITHOUT.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = g.iter().position(|c| *c == self.0) {
                g.remove(i);
            }
        }
    }
    pub(crate) fn no_hardware(codec: &str) -> bool {
        WITHOUT.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|c| c == codec)
    }
    /// Where the preparing of sound stands still while it is held: before it gets a turn (what a busy Mac does), or with the turn just taken.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Turn {
        Queue,
        Start,
    }
    /// How often each is held, and how many stand at the start.
    static TURNS: Mutex<([u32; 2], u32)> = Mutex::new(([0; 2], 0));
    /// As long as it lives.
    pub struct Held(Turn);
    pub fn hold_sound(t: Turn) -> Held {
        TURNS.lock().unwrap_or_else(|e| e.into_inner()).0[t as usize] += 1;
        Held(t)
    }
    impl Drop for Held {
        fn drop(&mut self) {
            TURNS.lock().unwrap_or_else(|e| e.into_inner()).0[self.0 as usize] -= 1
        }
    }
    /// How many sounds have their turn and stand at the start.
    pub fn standing() -> u32 {
        TURNS.lock().unwrap_or_else(|e| e.into_inner()).1
    }
    pub(crate) fn held(t: Turn) -> bool {
        TURNS.lock().unwrap_or_else(|e| e.into_inner()).0[t as usize] > 0
    }
    pub(crate) fn stand() {
        let count = |by: i32| {
            let mut g = TURNS.lock().unwrap_or_else(|e| e.into_inner());
            g.1 = g.1.saturating_add_signed(by)
        };
        if held(Turn::Start) {
            count(1);
            while held(Turn::Start) {
                std::thread::sleep(Duration::from_millis(1))
            }
            count(-1)
        }
    }
    pub fn set_patience(d: Option<Duration>) {
        RULES.write().unwrap_or_else(|e| e.into_inner()).2 = d
    }
    /// What the system's decoders really said that was no success: when, the status, in hardware, and how many sessions there were in hardware
    /// and in software.
    pub type Said = (Instant, i32, bool, i32, i32);
    static SAID: Mutex<Vec<Said>> = Mutex::new(Vec::new());
    static ALIVE: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(0)];
    pub fn alive() -> (i32, i32) {
        (ALIVE[0].load(Relaxed), ALIVE[1].load(Relaxed))
    }
    pub fn said() -> Vec<Said> {
        std::mem::take(&mut SAID.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(crate) fn count(hardware: bool, by: i32) {
        ALIVE[!hardware as usize].fetch_add(by, Relaxed);
    }
    pub(crate) fn note(status: i32, hardware: bool) {
        if status != 0 {
            let mut g = SAID.lock().unwrap_or_else(|e| e.into_inner());
            if g.len() < 100_000 {
                g.push((Instant::now(), status, hardware, alive().0, alive().1))
            }
        }
    }
    pub(crate) fn patience() -> Option<Duration> {
        RULES.read().unwrap_or_else(|e| e.into_inner()).2
    }
    fn ask(p: &Path, sample: Option<u32>) -> Option<i32> {
        let g = RULES.read().unwrap_or_else(|e| e.into_inner());
        g.0.iter().find_map(|r| (r.1)(p, sample))
    }
    pub(crate) fn decode(p: &Path, sample: u32) -> Option<i32> {
        ask(p, Some(sample))
    }
    pub(crate) fn open(p: &Path) -> Option<i32> {
        ask(p, None)
    }
}

/// Pictures and sound of this moment for who looks at them elsewhere.
pub mod live {
    pub use crate::imp::live::{Aac, Avc, OnUnit, annex_b};
    pub use crate::imp::live::{Vp9, frame_of};
}
/// Recording the screen, windows and cameras (hw-screen-capture): what is there, whether macOS lets it be recorded, and its pictures as they come.
pub mod card;
/// Cameras on a cable (photo-tether).
pub mod still_camera {
    pub use crate::imp::still_camera::{StillCamera, find, stop_looking};
}
pub mod capture {
    pub use crate::imp::eye::{RATES, Stream, ask_for_camera, ask_for_screen, camera, camera_as, camera_permission, cameras, displays, may_see_screen, screen, windows};
    /// One picture, and the host time (ns) at which it was there.
    #[derive(Clone)]
    pub struct Picture {
        pub host: u64,
        /// The frame of its time code, where it has one (capture cards).
        pub timecode: Option<i64>,
        /// 4:2:0 of 8 bits, video range.
        pub pixels: crate::PixelBuffer,
    }
    pub type OnPicture = std::sync::Arc<dyn Fn(Picture) + Send + Sync>;
    /// Stereo, interleaved, 48 kHz; the host time of the first sample.
    pub type OnSound = std::sync::Arc<dyn Fn(&[f32], u64) + Send + Sync>;
    /// A size of pictures that a camera or a capture stick gives, and its rates.
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
    pub struct Format {
        pub width: u32,
        pub height: u32,
        pub rates: Vec<f64>,
    }
    /// A display, window or camera that is there.
    #[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
    pub struct Seen {
        /// "display:1", "window:123", "camera:0x14"
        pub id: String,
        pub name: String,
        pub width: u32,
        pub height: u32,
        pub main: bool,
        /// Of a camera: it is not of this Mac (a capture stick, a camera of USB).
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        pub external: bool,
        /// Of a camera: what it gives.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        pub formats: Vec<Format>,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Permission {
        Granted,
        Denied,
        Undetermined,
        NotTheApp,
    }
}
