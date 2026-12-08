//! VTCompressionSession wrapper: asynchronous hardware encoding; compressed frames arrive in decode order on VideoToolbox threads.
//!
//! The encoder reads source buffers by DMA; memory that disappears under it panics the machine (macOS 27.0.1, dart-ave0). Therefore:
//! a source buffer is retained here from before it is submitted until its callback has come and `SPENT` later ones too; a buffer that is
//! still inside cannot be submitted again; a session is only ever invalidated after `CompleteFrames` returned, on every path (finish,
//! cancel, error, drop); sessions of one process are created and torn down one after the other with a pause; and if a frame never comes
//! back, its buffer is leaked on purpose.
use crate::imp::cf::*;
use crate::{Profile, VideoCodec, WriterSettings};
use objc2_core_foundation::*;
use objc2_core_media::*;
use objc2_core_video::*;
use objc2_video_toolbox::*;
use pn_base::*;
use pn_gpu::{NewPixelBuffer, PixelBuffer, fourcc, fourcc_str};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One compressed access unit.
pub struct Encoded {
    sb: CFRetained<CMSampleBuffer>,
    pub frame: i64,
    pub sync: bool,
}
// SAFETY: the sample buffer is complete and never mutated after the encoder delivered it; retain counts are atomic.
unsafe impl Send for Encoded {}
impl Encoded {
    /// Calls f with the compressed bytes (copied only when they are not contiguous).
    pub fn with_bytes<R>(&self, f: impl FnOnce(&[u8]) -> R) -> Result<R> {
        // SAFETY: valid sample buffer.
        let bb = unsafe { self.sb.data_buffer() }.context("encoded sample without data")?;
        // SAFETY: out pointers are valid; the block stays alive and unchanged while bb is held.
        unsafe {
            let total = bb.data_length();
            let (mut here, mut p) = (0usize, std::ptr::null_mut::<c_char>());
            let r = bb.data_pointer(0, &mut here, std::ptr::null_mut(), &mut p);
            if r == 0 && here == total && !p.is_null() {
                return Ok(f(std::slice::from_raw_parts(p as *const u8, total)));
            }
            let mut v = vec![0u8; total];
            let dst = NonNull::new(v.as_mut_ptr()).context("empty sample")?;
            check(bb.copy_data_bytes(0, total, dst.cast()), "reading encoded data")?;
            Ok(f(&v))
        }
    }
    /// Codec configuration atoms (avcC, hvcC) of the stream.
    pub fn atoms(&self) -> Vec<(String, Vec<u8>)> {
        // SAFETY: valid sample buffer, constant key.
        let ext = unsafe {
            self.sb.format_description().and_then(|fd| fd.extension(kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms))
        };
        let Some(d) = ext.and_then(|e| e.downcast::<CFDictionary>().ok()) else { return vec![] };
        let (k, v) = typed(&d).to_vecs();
        k.iter().zip(&v).filter_map(|(k, v)| Some((k.to_string(), v.downcast_ref::<CFData>()?.to_vec()))).collect()
    }
}
pub trait Output: Send + Sync {
    fn encoded(&self, r: std::result::Result<Encoded, i32>);
}
/// The second picture of a frame of two eyes is held under the number of the frame with this in it.
const OTHER: i64 = 1 << 62;
/// Source buffers kept beyond their callback.
const SPENT: usize = 3;
/// Pause between tearing a session down and touching the encoder again.
const PAUSE: Duration = Duration::from_millis(100);
/// Source buffers the hardware may still read.
#[derive(Default)]
struct Held {
    flying: Vec<(i64, PixelBuffer)>,
    spent: VecDeque<PixelBuffer>,
}
impl Held {
    fn contains(&self, pb: &PixelBuffer) -> bool {
        self.flying.iter().any(|f| std::ptr::eq(f.1.cf(), pb.cf())) || self.spent.iter().any(|f| std::ptr::eq(f.cf(), pb.cf()))
    }
    /// The frame came back; returns what may be released.
    fn landed(&mut self, frame: i64) -> Option<PixelBuffer> {
        let k = self.flying.iter().position(|f| f.0 == frame)?;
        self.spent.push_back(self.flying.swap_remove(k).1);
        if self.spent.len() > SPENT { self.spent.pop_front() } else { None }
    }
}
struct Cb {
    out: Arc<dyn Output>,
    held: parking_lot::Mutex<Held>,
    /// Of a constant rate.
    rein: Option<parking_lot::Mutex<super::held::Rein>>,
}
/// Creation and teardown of sessions never overlap within a process; the value is when the last teardown ended.
static GATE: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);
fn gate() -> parking_lot::MutexGuard<'static, Option<Instant>> {
    let g = GATE.lock();
    if let Some(left) = g.and_then(|t| PAUSE.checked_sub(t.elapsed())) {
        std::thread::sleep(left)
    }
    g
}
unsafe extern "C-unwind" fn on_encoded(
    refcon: *mut c_void,
    frame: *mut c_void,
    status: i32,
    info: VTEncodeInfoFlags,
    sb: *mut CMSampleBuffer,
) {
    // SAFETY: refcon is the Box<Cb> owned by the Encoder, released only after the session is invalidated.
    let cb = unsafe { &*(refcon as *const Cb) };
    let r = match NonNull::new(sb) {
        Some(p) if status == 0 => {
            // SAFETY: valid sample buffer for the duration of the callback; we take our own reference.
            let sb = unsafe { CFRetained::retain(p) };
            let sync = is_sync(&sb);
            if let Some(r) = &cb.rein {
                // SAFETY: plain getters of a valid sample buffer.
                r.lock().came(unsafe { sb.data_buffer().map_or(0, |b| b.data_length()) } as f64 * 8.0)
            }
            Ok(Encoded { sb, frame: frame as i64, sync })
        }
        _ if status == 0 && info.contains(VTEncodeInfoFlags::FrameDropped) => Err(kVTVideoEncoderMalfunctionErr),
        _ => Err(if status == 0 { kVTVideoEncoderMalfunctionErr } else { status }),
    };
    // unwinding into VideoToolbox would abort
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| cb.out.encoded(r)))).is_err() {
        loge!("media", "internal error while receiving an encoded frame")
    }
    let free = {
        let mut h = cb.held.lock();
        (h.landed(frame as i64), h.landed(frame as i64 ^ OTHER))
    };
    drop(free);
}
fn is_sync(sb: &CMSampleBuffer) -> bool {
    // SAFETY: valid sample buffer; the array holds CFDictionaries with CFString keys.
    unsafe {
        let Some(a) = sb.sample_attachments_array(false) else { return true };
        let a = &*(&*a as *const CFArray as *const CFArray<Dict>);
        let Some(d) = a.get(0) else { return true };
        !d.get(kCMSampleAttachmentKey_NotSync).and_then(|v| as_bool(&v)).unwrap_or(false)
    }
}
/// Full-range sibling of an encoder input format.
pub fn input_format(s: &WriterSettings) -> u32 {
    if s.alpha.is_some() {
        return fourcc(if s.codec.is_prores() { b"s4as" } else { b"v0a8" });
    }
    let f = s.codec.pixel_format();
    if !s.full_range || s.codec.is_prores() {
        return f;
    }
    fourcc(match &f.to_be_bytes() {
        b"420v" => b"420f",
        b"x420" => b"xf20",
        b"x422" => b"xf22",
        b"x444" => b"xf44",
        _ => return f,
    })
}
pub fn codec_type(c: VideoCodec) -> u32 {
    use VideoCodec::*;
    fourcc(match c {
        H264 => b"avc1",
        Hevc | Hevc10 | Hevc42210 => b"hvc1",
        Prores422Proxy => b"apco",
        Prores422Lt => b"apcs",
        Prores422 => b"apcn",
        Prores422Hq => b"apch",
        Prores4444 => b"ap4h",
        Prores4444Xq => b"ap4x",
        Av1 | Av1Ten => b"av01",
        Vp9 | Vp9Ten => b"vp09",
        // (not one of QuickTime: VC-3 is written into MXF alone)
        DnxhrLb | DnxhrSq | DnxhrHq | DnxhrHqx | Dnxhr444 => b"vc-3",
        // (of MXF: ST 422 says the coding by its label, not by a four-character code)
        Jpeg2000 | Htj2k => b"mjp2",
    })
}
/// What decides about the size of a file.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum RateControl {
    /// Bits a second on average; bytes in any second at most, unless the encoder looks ahead or comes twice: it begins with both no more (macOS 27.0.1,
    /// every codec and size: -17691).
    Average { bits: i64, most_bytes: Option<i64> },
    /// Bits of every second at most; seconds that the encoder may be ahead of them (macOS 26; before, it has a buffer of its own).
    Constant { bits: i64, buffer: f64 },
    /// 0 to 1.
    Quality(f64),
}
/// The settings of H.264 and HEVC as the session is told them.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Coding {
    pub intra: bool,
    pub b_frames: bool,
    /// Frames and seconds between key frames at most; None: as the codec likes it.
    pub key_every: Option<(i32, f64)>,
    pub rate: RateControl,
}
pub fn coding(s: &WriterSettings) -> Coding {
    let secs = s.gop_secs as f64;
    Coding {
        intra: s.all_intra,
        // (baseline has none)
        b_frames: s.b_frames && !(s.codec == VideoCodec::H264 && s.profile == Profile::Baseline),
        key_every: (secs > 0.0).then(|| (((secs * s.rate.fps()).round() as i32).max(1), secs)),
        rate: if s.bitrate > 0 && s.constant {
            RateControl::Constant { bits: s.bitrate as i64, buffer: super::held::AHEAD }
        } else if s.bitrate > 0 { RateControl::Average { bits: s.bitrate as i64, most_bytes: (!s.multi_pass && !s.two_passes).then_some((s.bitrate / 8 * 2) as i64) } } else { RateControl::Quality(s.quality.clamp(0., 1.) as f64) },
    }
}
/// The profile and level of H.264 and HEVC, as the system calls them.
pub fn profile(s: &WriterSettings) -> &'static CFString {
    // SAFETY: constant keys exported by VideoToolbox.
    unsafe {
        match s.codec {
            VideoCodec::H264 => {}
            VideoCodec::Hevc => return kVTProfileLevel_HEVC_Main_AutoLevel,
            VideoCodec::Hevc10 => return kVTProfileLevel_HEVC_Main10_AutoLevel,
            _ => return kVTProfileLevel_HEVC_Main42210_AutoLevel,
        }
        match (s.profile, s.level) {
            (Profile::Baseline, 31) => kVTProfileLevel_H264_Baseline_3_1,
            (Profile::Baseline, 40) => kVTProfileLevel_H264_Baseline_4_0,
            (Profile::Baseline, 41) => kVTProfileLevel_H264_Baseline_4_1,
            (Profile::Baseline, 42) => kVTProfileLevel_H264_Baseline_4_2,
            (Profile::Baseline, 50) => kVTProfileLevel_H264_Baseline_5_0,
            (Profile::Baseline, 51) => kVTProfileLevel_H264_Baseline_5_1,
            (Profile::Baseline, 52) => kVTProfileLevel_H264_Baseline_5_2,
            (Profile::Baseline, _) => kVTProfileLevel_H264_Baseline_AutoLevel,
            (Profile::Main, 31) => kVTProfileLevel_H264_Main_3_1,
            (Profile::Main, 40) => kVTProfileLevel_H264_Main_4_0,
            (Profile::Main, 41) => kVTProfileLevel_H264_Main_4_1,
            (Profile::Main, 42) => kVTProfileLevel_H264_Main_4_2,
            (Profile::Main, 50) => kVTProfileLevel_H264_Main_5_0,
            (Profile::Main, 51) => kVTProfileLevel_H264_Main_5_1,
            (Profile::Main, 52) => kVTProfileLevel_H264_Main_5_2,
            (Profile::Main, _) => kVTProfileLevel_H264_Main_AutoLevel,
            (_, 31) => kVTProfileLevel_H264_High_3_1,
            (_, 40) => kVTProfileLevel_H264_High_4_0,
            (_, 41) => kVTProfileLevel_H264_High_4_1,
            (_, 42) => kVTProfileLevel_H264_High_4_2,
            (_, 50) => kVTProfileLevel_H264_High_5_0,
            (_, 51) => kVTProfileLevel_H264_High_5_1,
            (_, 52) => kVTProfileLevel_H264_High_5_2,
            _ => kVTProfileLevel_H264_High_AutoLevel,
        }
    }
}
/// What is wrong with a profile and a level for pictures of a size, at a rate and bits a second (ITU-T H.264, table A-1).
pub fn level_problem(s: &WriterSettings) -> Option<String> {
    // (level, macroblocks a second, of a picture, kbit/s of baseline and main)
    const LEVELS: [(u8, u64, u64, u64); 7] = [(31, 108_000, 3600, 14_000), (40, 245_760, 8192, 20_000), (41, 245_760, 8192, 50_000), (42, 522_240, 8704, 50_000), (50, 589_824, 22_080, 135_000), (51, 983_040, 36_864, 240_000), (52, 2_073_600, 36_864, 240_000)];
    if s.codec != VideoCodec::H264 {
        let what = if s.level > 0 { "level" } else { "profile" };
        if s.codec.is_soft() {
            return (s.level > 0 || s.profile != Profile::Auto).then(|| format!("{what} is of H.264; AV1 and VP9 have the profile of their depth"));
        }
        return (s.level > 0 || s.profile != Profile::Auto).then(|| format!("{what} is of H.264; H.265 has the profile of its depth and the lowest level that fits"));
    }
    if s.level == 0 {
        return None;
    }
    let mb = s.width.div_ceil(16) as u64 * s.height.div_ceil(16) as u64;
    let fps = s.rate.fps();
    let most = |l: &(u8, u64, u64, u64)| if matches!(s.profile, Profile::Baseline | Profile::Main) { l.3 } else { l.3 * 5 / 4 } * 1000;
    let fits = |l: &(u8, u64, u64, u64)| mb <= l.2 && (mb as f64 * fps) <= l.1 as f64 && s.bitrate <= most(l);
    let Some(l) = LEVELS.iter().find(|l| l.0 == s.level) else { return Some(format!("there is no level {}", s.level as f32 / 10.0)) };
    if fits(l) {
        return None;
    }
    let name = |n: u8| format!("{}.{}", n / 10, n % 10);
    let next = LEVELS.iter().find(|l| fits(l)).map_or("H.265 holds them".to_string(), |l| format!("level {} holds them", name(l.0)));
    Some(format!("level {} of H.264 does not hold {} × {} at {fps:.5} fps{}; {next}, or choose level auto", name(s.level), s.width, s.height, if s.bitrate > 0 { format!(" and {} Mb/s", s.bitrate as f64 / 1e6) } else { String::new() }).replace(".00000", ""))
}
/// Mastering display (Rec.2020 container, the display that is said) and content light level payloads as H.265 SEI / ISO boxes carry them.
pub fn mastering(s: &WriterSettings) -> Option<[u8; 24]> {
    if s.master_max <= 0.0 {
        return None;
    }
    let mut o = [0u8; 24];
    // G, B, R, white in units of 0.00002
    let [r, g, b] = s.master_display.primaries();
    for (i, v) in [g, b, r, [0.3127, 0.3290]].concat().iter().enumerate() {
        o[i * 2..i * 2 + 2].copy_from_slice(&((v * 50000.0f64).round() as u16).to_be_bytes())
    }
    o[16..20].copy_from_slice(&((s.master_max as f64 * 10000.0).round() as u32).to_be_bytes());
    o[20..24].copy_from_slice(&((s.master_min as f64 * 10000.0).round() as u32).to_be_bytes());
    Some(o)
}
pub fn light_level(s: &WriterSettings) -> Option<[u8; 4]> {
    if s.max_cll <= 0.0 && s.max_fall <= 0.0 {
        return None;
    }
    Some(stored(s.max_cll, s.max_fall))
}
/// As the box and the SEI message store it.
fn stored(max_cll: f32, max_fall: f32) -> [u8; 4] {
    let n = |v: f32| (v.round().clamp(1., 65534.) as u16).to_be_bytes();
    let ([a, b], [c, d]) = (n(max_cll), n(max_fall));
    [a, b, c, d]
}
/// The same for what is corrected in a stream that is written: there is no room for the byte that is put behind two zeros where 0 to 3 follows. A MaxCLL
/// that ends in such (a multiple of 256, with a MaxFALL under 4) is one nit higher; every other value is what it is.
pub fn light_bytes(max_cll: f32, max_fall: f32) -> [u8; 4] {
    let mut o = stored(max_cll, max_fall);
    if o[1] == 0 && o[2] == 0 && o[3] < 4 {
        o[1] = 1
    }
    o
}
/// Places of the content light level in the metadata of a temporal unit of AV1 (AV1 Bitstream and Decoding Process Specification 1.0.0, 5.3, 5.8: metadata_type 1).
pub fn light_places_av1(d: &[u8]) -> Vec<usize> {
    let (mut at, mut out) = (0usize, vec![]);
    while let Some(h) = d.get(at).copied().filter(|h| h & 0x82 == 2) {
        at += 1 + (h >> 2 & 1) as usize;
        let mut n = 0usize;
        for i in 0..8 {
            let Some(b) = d.get(at).copied() else { return out };
            at += 1;
            n |= ((b & 127) as usize) << (i * 7);
            if b & 128 == 0 {
                break;
            }
        }
        if h >> 3 & 15 == 5 && n >= 5 && d.get(at) == Some(&1) {
            out.push(at + 1);
        }
        let Some(next) = at.checked_add(n) else { return out };
        at = next;
    }
    out
}
/// Places of the content light level in the SEI messages of an HEVC access unit (length-prefixed units, 4 bytes each).
pub fn light_places(d: &[u8]) -> Vec<usize> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(n) = d.get(at..at + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()) as usize) {
        let Some(unit) = d.get(at + 4..at + 4 + n).filter(|u| u.len() > 2) else { break };
        let kind = unit[0] >> 1 & 0x3f;
        if kind < 32 {
            // pictures: what describes them is in front
            break;
        }
        if kind == 39 {
            // without emulation prevention, each byte with its place
            let mut raw: Vec<(usize, u8)> = vec![];
            let mut zeros = 0;
            for (i, b) in unit.iter().enumerate().skip(2) {
                if zeros >= 2 && *b == 3 {
                    zeros = 0;
                    continue;
                }
                zeros = if *b == 0 { zeros + 1 } else { 0 };
                raw.push((at + 4 + i, *b));
            }
            let mut p = 0;
            // the last byte closes the unit
            while p + 2 < raw.len() {
                let mut num = || {
                    let mut v = 0usize;
                    while let Some((_, b)) = raw.get(p) {
                        p += 1;
                        v += *b as usize;
                        if *b != 255 {
                            break;
                        }
                    }
                    v
                };
                let (what, len) = (num(), num());
                if what == 144 && len == 4 && raw.get(p + 3).is_some_and(|e| e.0 == raw[p].0 + 3) {
                    out.push(raw[p].0);
                }
                p += len;
            }
        }
        at += 4 + n;
    }
    out
}

/// Turns on the hardware encoder while `POUNCE_ENCODER_LOCK` names a lock file (test suites, agents): one process at a time, two sessions in
/// it. Encoding from several processes at once was followed by a kernel panic in the encoder's IOMMU (macOS 27.0.1, dart-ave0).
pub struct Turn(#[expect(dead_code, reason = "held for its lock")] Arc<std::fs::File>);
static TURNS: parking_lot::Mutex<(u32, std::sync::Weak<std::fs::File>)> = parking_lot::Mutex::new((0, std::sync::Weak::new()));
static FREE: parking_lot::Condvar = parking_lot::Condvar::new();
impl Turn {
    const SESSIONS: u32 = 2;
    /// None when nobody asked for turns. Never lets a further session through: after two minutes without a free place it is an error.
    fn take() -> Result<Option<Turn>> {
        let Some(path) = std::env::var_os("POUNCE_ENCODER_LOCK").filter(|p| !p.is_empty()) else { return Ok(None) };
        let mut t = TURNS.lock();
        while t.0 >= Self::SESSIONS {
            ensure!(!FREE.wait_for(&mut t, std::time::Duration::from_secs(120)).timed_out(), "the hardware encoder is busy ({} sessions in this process)", t.0);
        }
        let f = match t.1.upgrade() {
            Some(f) => f,
            None => {
                let f = std::fs::File::options().create(true).append(true).open(path).context("POUNCE_ENCODER_LOCK")?;
                f.lock().context("POUNCE_ENCODER_LOCK")?;
                let f = Arc::new(f);
                t.1 = Arc::downgrade(&f);
                f
            }
        };
        t.0 += 1;
        Ok(Some(Turn(f)))
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        TURNS.lock().0 -= 1;
        FREE.notify_one();
    }
}

/// Other system code that reaches the hardware encoder (HEIC pictures) waits for its turn and stays clear of session setup and teardown.
pub fn exclusive() -> Result<impl Sized> {
    let turn = Turn::take()?;
    Ok((gate(), turn))
}
/// None when nobody asked for turns.
pub fn turn() -> Result<Option<Turn>> {
    Turn::take()
}
pub struct Encoder {
    /// Released by `drop`, after it was invalidated and before the buffers it read from.
    s: ManuallyDrop<CFRetained<VTCompressionSession>>,
    cb: *mut Cb,
    _turn: Option<Turn>,
    pub hardware: bool,
    format: u32,
    size: (u32, u32),
    color: Vec<(&'static CFString, CFRetained<CFString>)>,
    without: &'static [&'static str],
}
// SAFETY: VTCompressionSession is thread-safe; Cb is Sync and outlives the session.
unsafe impl Send for Encoder {}
unsafe impl Sync for Encoder {}
impl Encoder {
    pub fn new(s: &WriterSettings, out: Arc<dyn Output>) -> Result<Encoder> {
        ensure!(
            s.width > 0 && s.height > 0 && s.width.is_multiple_of(2) && s.height.is_multiple_of(2),
            "frame size {}x{} is not supported: width and height must be even",
            s.width,
            s.height
        );
        ensure!(s.rate.num > 0 && s.rate.den > 0, "bad frame rate");
        let without = if s.two_passes { super::twice::left_out(s) } else { &[] };
        // (the cap of every second is the program's own; the mode of quality refuses it, macOS 27.0.1: -17691)
        const LIMIT: &[&str] = super::twice::LEFT_OUT[1];
        if s.eyes.is_some() {
            // what the program asks for by itself stands in the way of two layers: no more of it is left out than has to be
            let mut first = None;
            for b_frames in [s.b_frames, false] {
                let s = WriterSettings { b_frames, ..s.clone() };
                for without in super::twice::LEFT_OUT {
                    match Encoder::begin(&s, out.clone(), turn()?, without) {
                        Ok(x) => {
                            logi!("media", "{:?} of both eyes begins without {without:?}, B-frames {b_frames}", s.codec);
                            return Ok(x);
                        }
                        Err(e) => first = first.or(Some(e)),
                    }
                }
            }
            return Err(first.unwrap_or_else(|| anyhow!("no encoder of both eyes")));
        }
        match Encoder::begin(s, out.clone(), turn()?, without) {
            Err(e) if s.multi_pass && without.is_empty() && matches!(coding(s).rate, RateControl::Average { .. }) => match Encoder::begin(s, out, turn()?, LIMIT) {
                Ok(x) => {
                    logi!("media", "{:?} in its mode of quality begins without a cap of every second: {e:#}", s.codec);
                    Ok(x)
                }
                Err(_) => Err(e),
            },
            r => r,
        }
    }
    /// `without`: settings of the program that are left out (their names in `configure`).
    pub fn begin(s: &WriterSettings, out: Arc<dyn Output>, turn: Option<Turn>, without: &'static [&'static str]) -> Result<Encoder> {
        let format = input_format(s);
        let attrs = pn_gpu::pixel_attributes(format, Some((s.width, s.height)));
        let rein = match coding(s).rate {
            // (of two passes the first one is written nowhere)
            RateControl::Constant { bits, buffer } if !s.codec.is_prores() && !s.two_passes => Some(super::held::Rein::new(bits as f64, s.rate.fps(), buffer).into()),
            _ => None,
        };
        let cb = Box::into_raw(Box::new(Cb { out, held: Default::default(), rein }));
        let mut p: *mut VTCompressionSession = std::ptr::null_mut();
        let quiet = gate();
        // SAFETY: constant key; all references valid for the call; cb outlives the session.
        let r = unsafe {
            let spec = dict(&[(kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder, cfbool(true))]);
            VTCompressionSession::create(
                None,
                s.width as i32,
                s.height as i32,
                if s.alpha.is_some() && s.codec == VideoCodec::Hevc { fourcc(b"muxa") } else { codec_type(s.codec) },
                Some(untyped(&spec)),
                Some(attrs.as_opaque()),
                None,
                Some(on_encoded),
                cb as *mut c_void,
                NonNull::from(&mut p),
            )
        };
        drop(quiet);
        let Some(sess) = own(p).filter(|_| r == 0) else {
            // SAFETY: no session exists, nobody else holds cb.
            drop(unsafe { Box::from_raw(cb) });
            bail!("this Mac cannot encode {:?} at {}x{}: {}", s.codec, s.width, s.height, os_err(r));
        };
        let mut e =
            Encoder { s: ManuallyDrop::new(sess), cb, _turn: turn, hardware: false, format, size: (s.width, s.height), color: vec![], without };
        // (the gate is free again before a failure drops the encoder)
        let ready = {
            let _quiet = gate();
            e.configure(s)
        };
        ready?;
        Ok(e)
    }
    fn set(&self, what: &str, k: &CFString, v: &CFType, required: bool) -> Result<()> {
        if self.without.contains(&what) {
            return Ok(());
        }
        let r = vt_set(self.s.as_ref(), k, v);
        if r == 0 {
            return Ok(());
        }
        ensure!(!required, "the encoder rejected {what}: {}", os_err(r));
        logd!("media", "encoder option {what} not applied: {}", os_err(r));
        Ok(())
    }
    fn configure(&mut self, s: &WriterSettings) -> Result<()> {
        let fps = s.rate.fps();
        let prores = s.codec.is_prores();
        // SAFETY: constant keys exported by VideoToolbox/CoreVideo throughout.
        unsafe {
            self.set("real-time mode", kVTCompressionPropertyKey_RealTime, cfbool(false), false)?;
            self.set("expected frame rate", kVTCompressionPropertyKey_ExpectedFrameRate, cfnumf(fps).as_ref(), false)?;
            let tags = [
                (
                    "color primaries",
                    kVTCompressionPropertyKey_ColorPrimaries,
                    kCVImageBufferColorPrimariesKey,
                    CVColorPrimariesGetStringForIntegerCodePoint(s.primaries as i32),
                ),
                (
                    "transfer function",
                    kVTCompressionPropertyKey_TransferFunction,
                    kCVImageBufferTransferFunctionKey,
                    CVTransferFunctionGetStringForIntegerCodePoint(s.transfer as i32),
                ),
                (
                    "color matrix",
                    kVTCompressionPropertyKey_YCbCrMatrix,
                    kCVImageBufferYCbCrMatrixKey,
                    CVYCbCrMatrixGetStringForIntegerCodePoint(s.matrix as i32),
                ),
            ];
            // 2 is said by saying nothing
            for ((what, key, attachment, v), code) in tags.into_iter().zip([s.primaries, s.transfer, s.matrix]) {
                if let Some(v) = v.filter(|_| code != 2) {
                    self.set(what, key, v.as_ref(), !prores)?;
                    self.color.push((attachment, v));
                }
            }
            if let (w, h, true) = (s.par.0, s.par.1, s.par.0 != s.par.1) {
                let (w, h) = (cfnum32(w as i32), cfnum32(h as i32));
                let par = dict(&[
                    (kCMFormatDescriptionKey_PixelAspectRatioHorizontalSpacing, w.as_ref()),
                    (kCMFormatDescriptionKey_PixelAspectRatioVerticalSpacing, h.as_ref()),
                ]);
                self.set("pixel aspect", kVTCompressionPropertyKey_PixelAspectRatio, par.as_ref(), true)?;
            }
            if let Some(premultiplied) = s.alpha {
                self.set("alpha channel", kVTCompressionPropertyKey_PreserveAlphaChannel, cfbool(true), false)?;
                let mode = if premultiplied { kVTAlphaChannelMode_PremultipliedAlpha } else { kVTAlphaChannelMode_StraightAlpha };
                self.set("alpha mode", kVTCompressionPropertyKey_AlphaChannelMode, mode.as_ref(), false)?;
            }
            if !prores {
                self.set("profile", kVTCompressionPropertyKey_ProfileLevel, profile(s).as_ref(), true)?;
                if let Some(e) = &s.eyes {
                    let pair = || CFArray::from_retained_objects(&[cfnum32(0), cfnum32(1)]);
                    let (layers, views, eyes) = (pair(), pair(), pair());
                    self.set("layers of both eyes", kVTCompressionPropertyKey_MVHEVCVideoLayerIDs, layers.as_opaque().as_ref(), true)?;
                    self.set("views of both eyes", kVTCompressionPropertyKey_MVHEVCViewIDs, views.as_opaque().as_ref(), true)?;
                    self.set("which view is which eye", kVTCompressionPropertyKey_MVHEVCLeftAndRightViewIDs, eyes.as_opaque().as_ref(), true)?;
                    self.set("left eye", kVTCompressionPropertyKey_HasLeftStereoEyeView, cfbool(true), false)?;
                    self.set("right eye", kVTCompressionPropertyKey_HasRightStereoEyeView, cfbool(true), false)?;
                    if e.baseline > 0 {
                        self.set("baseline", kVTCompressionPropertyKey_StereoCameraBaseline, cfnum(e.baseline as i64).as_ref(), false)?;
                    }
                }
                if s.codec == VideoCodec::H264 && s.profile != Profile::Baseline {
                    self.set("CABAC", kVTCompressionPropertyKey_H264EntropyMode, kVTH264EntropyMode_CABAC.as_ref(), false)?;
                }
                let c = coding(s);
                if c.intra {
                    self.set("all-intra coding", kVTCompressionPropertyKey_AllowTemporalCompression, cfbool(false), true)?;
                    self.set("key frame interval", kVTCompressionPropertyKey_MaxKeyFrameInterval, cfnum32(1).as_ref(), true)?;
                } else {
                    self.set("B-frames", kVTCompressionPropertyKey_AllowFrameReordering, cfbool(c.b_frames), true)?;
                    // closed GOPs: every key frame is a clean cut point in every editor
                    self.set("closed GOPs", kVTCompressionPropertyKey_AllowOpenGOP, cfbool(false), false)?;
                    if let Some((n, secs)) = c.key_every {
                        self.set("key frame interval", kVTCompressionPropertyKey_MaxKeyFrameInterval, cfnum32(n).as_ref(), true)?;
                        self.set("key frame interval", kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, cfnumf(secs).as_ref(), false)?;
                    }
                }
                match c.rate {
                    RateControl::Average { bits, most_bytes } => {
                        self.set("bit rate", kVTCompressionPropertyKey_AverageBitRate, cfnum(bits).as_ref(), true)?;
                        if let Some(most_bytes) = most_bytes {
                            let (bytes, secs) = (cfnum(most_bytes), cfnumf(1.0));
                            let limit = CFArray::from_objects(&[bytes.as_ref() as &CFType, secs.as_ref()]);
                            self.set("bit rate limit", kVTCompressionPropertyKey_DataRateLimits, limit.as_ref(), false)?;
                        }
                    }
                    RateControl::Constant { bits, buffer } => {
                        self.set("constant bit rate", kVTCompressionPropertyKey_ConstantBitRate, cfnum(bits).as_ref(), true)?;
                        // (its name: the constant is not there before macOS 26; of the ways to ask for a rate this one holds it best)
                        self.set("buffer of the rate", &cfstr("VBVBufferDuration"), cfnumf(buffer).as_ref(), false)?;
                    }
                    RateControl::Quality(q) => self.set("quality", kVTCompressionPropertyKey_Quality, cfnumf(q).as_ref(), true)?,
                }
                // the encoder's fast mode (about 1.6× the speed); its quality mode where that is asked for, and for a constant rate: in the fast one a rate is
                // kept more loosely and otherwise from run to run
                let fast = !s.multi_pass && !matches!(c.rate, RateControl::Constant { .. });
                self.set("speed mode", kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality, cfbool(fast), false)?;
                // (a look ahead and two passes exclude each other: VTCompressionProperties.h)
                if s.multi_pass && !s.two_passes {
                    // frames come once
                    let n = ((fps * 0.7).round() as i32).clamp(8, 48);
                    logi!("media", "a {n}-frame look-ahead");
                    self.set("look-ahead", kVTCompressionPropertyKey_SuggestedLookAheadFrameCount, cfnum32(n).as_ref(), false)?;
                }
                if s.two_passes {
                    self.passes()?
                }
                // (of HLG the system makes the metadata of Dolby Vision 8.4: VTCompressionProperties.h)
                if matches!(s.transfer, 16 | 18) {
                    let how = if s.transfer == 16 || s.dolby_vision { kVTHDRMetadataInsertionMode_Auto } else { kVTHDRMetadataInsertionMode_None };
                    self.set("HDR metadata", kVTCompressionPropertyKey_HDRMetadataInsertionMode, how.as_ref(), s.dolby_vision)?;
                }
                if let Some(m) = mastering(s).filter(|_| s.transfer == 16) {
                    self.set(
                        "mastering display",
                        kVTCompressionPropertyKey_MasteringDisplayColorVolume,
                        cfdata(&m).as_ref(),
                        s.codec != VideoCodec::H264,
                    )?;
                }
                if let Some(c) = light_level(s).filter(|_| s.transfer == 16) {
                    self.set(
                        "content light level",
                        kVTCompressionPropertyKey_ContentLightLevelInfo,
                        cfdata(&c).as_ref(),
                        s.codec != VideoCodec::H264,
                    )?;
                }
            }
            check(self.s.prepare_to_encode_frames(), "preparing the encoder")?;
            self.hardware = vt_get_bool(self.s.as_ref(), kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder).unwrap_or(false);
            if !self.hardware {
                logw!("media", "{:?} at {}x{} is encoded in software on this Mac", s.codec, s.width, s.height)
            }
        }
        Ok(())
    }
    /// Pictures of this moment: each is wanted before the next one comes.
    pub fn at_once(&self) {
        // SAFETY: constant keys exported by VideoToolbox.
        unsafe {
            let _ = self.set("real-time mode", kVTCompressionPropertyKey_RealTime, cfbool(true), false);
            let _ = self.set("pictures it may hold", kVTCompressionPropertyKey_MaxFrameDelayCount, cfnum32(1).as_ref(), false);
        }
    }
    pub fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        // SAFETY: valid session.
        let pool = unsafe { self.s.pixel_buffer_pool() }.context("the encoder has no buffer pool")?;
        let mut p: *mut CVPixelBuffer = std::ptr::null_mut();
        // SAFETY: valid pool and out pointer.
        let r = unsafe { CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut p)) };
        ensure!(r == 0, "cannot allocate an encoder buffer ({r})");
        // SAFETY: the pool just handed it out to us alone.
        Ok(unsafe { NewPixelBuffer::from_cf(own(p).context("no pixel buffer")?) })
    }
    /// Submit one frame; `frame` comes back with the compressed data.
    pub fn encode(&self, frame: i64, pb: &PixelBuffer, pts: CMTime, dur: CMTime) -> Result<()> {
        ensure!(
            pb.format() == self.format && (pb.width(), pb.height()) == self.size,
            "expected a {}x{} '{}' buffer, got {}x{} '{}'",
            self.size.0,
            self.size.1,
            fourcc_str(self.format),
            pb.width(),
            pb.height(),
            fourcc_str(pb.format())
        );
        // SAFETY: cb lives as long as self.
        let held = unsafe { &(*self.cb).held };
        // changing a buffer the hardware reads, attachments included, is not allowed
        ensure!(!held.lock().contains(pb), "this buffer is still being encoded");
        for (k, v) in &self.color {
            // SAFETY: tagging a buffer we own with constant keys; stops VideoToolbox from converting colors.
            unsafe { pb.cf().set_attachment(k, v.as_ref(), CVAttachmentMode::ShouldPropagate) }
        }
        self.rein_in();
        held.lock().flying.push((frame, pb.clone()));
        // SAFETY: valid session and buffer, retained until the callback; the frame number is passed by value.
        let r = unsafe { self.s.encode_frame(pb.cf(), pts, dur, None, frame as *mut c_void, std::ptr::null_mut()) };
        if r != 0 {
            // refused: no callback will come; kept a little longer all the same
            let free = held.lock().landed(frame);
            drop(free);
        }
        check(r, &format!("encoding frame {frame}"))
    }
    /// An encoder that is ahead of a constant rate is asked for less, until it is not.
    fn rein_in(&self) {
        // SAFETY: cb lives as long as self.
        let Some(b) = unsafe { &(*self.cb).rein }.as_ref().and_then(|r| r.lock().ask()) else { return };
        // SAFETY: a constant key; the session may be told another rate between two frames.
        let _ = self.set("constant bit rate", unsafe { kVTCompressionPropertyKey_ConstantBitRate }, cfnum(b).as_ref(), false);
    }
    /// Submits both pictures of a frame: the layer of the left eye is the one that everybody sees.
    pub fn encode_eyes(&self, frame: i64, left: &PixelBuffer, right: &PixelBuffer, pts: CMTime, dur: CMTime) -> Result<()> {
        for pb in [left, right] {
            ensure!(pb.format() == self.format && (pb.width(), pb.height()) == self.size, "expected two {}x{} '{}' buffers", self.size.0, self.size.1, fourcc_str(self.format));
        }
        // SAFETY: cb lives as long as self.
        let held = unsafe { &(*self.cb).held };
        ensure!(!held.lock().contains(left) && !held.lock().contains(right), "this buffer is still being encoded");
        for (k, v) in &self.color {
            for pb in [left, right] {
                // SAFETY: tagging buffers we own with constant keys.
                unsafe { pb.cf().set_attachment(k, v.as_ref(), CVAttachmentMode::ShouldPropagate) }
            }
        }
        // SAFETY: constant categories; the tags are copied into the collections, which the array keeps.
        let group = unsafe {
            let tags = |layer: i64, eye: CMTag| -> Result<CFRetained<CMTagCollection>> {
                let t = [CMTag::with_s_int64_value(CMTagCategory::VideoLayerID, layer), eye];
                let mut p: *const CMTagCollection = std::ptr::null();
                check(CMTagCollection::create(None, t.as_ptr(), t.len() as _, NonNull::from(&mut p)), "naming a picture of two eyes")?;
                own(p as *mut CMTagCollection).context("no tags")
            };
            let of = [tags(0, kCMTagStereoLeftEye)?, tags(1, kCMTagStereoRightEye)?];
            let tags = CFArray::from_retained_objects(&of);
            let pics = CFArray::from_objects(&[left.cf(), right.cf()]);
            let mut p: *mut CMTaggedBufferGroup = std::ptr::null_mut();
            check(CMTaggedBufferGroup::create(None, tags.as_opaque(), pics.as_opaque(), NonNull::from(&mut p)), "joining two pictures")?;
            own(p).context("no group of pictures")?
        };
        self.rein_in();
        held.lock().flying.push((frame, left.clone()));
        held.lock().flying.push((frame ^ OTHER, right.clone()));
        // SAFETY: valid session and group; its buffers are retained until the callback.
        let r = unsafe { self.s.encode_multi_image_frame(&group, pts, dur, None, frame as *mut c_void, std::ptr::null_mut()) };
        if r != 0 {
            let free = {
                let mut h = held.lock();
                (h.landed(frame), h.landed(frame ^ OTHER))
            };
            drop(free);
        }
        check(r, &format!("encoding both eyes of frame {frame}"))
    }
    /// Two passes, which nothing but `WriterSettings::two_passes` asks for: what the first one finds is kept by the system, in a file that goes with the
    /// session.
    fn passes(&self) -> Result<()> {
        let mut p: *mut VTMultiPassStorage = std::ptr::null_mut();
        // SAFETY: valid out pointer, constant time range; without a name the system makes a file of its own.
        let r = unsafe { VTMultiPassStorage::create(None, None, kCMTimeRangeInvalid, None, NonNull::from(&mut p)) };
        let room = own(p).filter(|_| r == 0).with_context(|| format!("no room for what a first pass finds: {}", os_err(r)))?;
        // SAFETY: constant keys; the session keeps what it is given.
        unsafe {
            self.set("speed mode", kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality, cfbool(false), false)?;
            self.set("two passes", kVTCompressionPropertyKey_MultiPassStorage, room.as_ref(), true)
        }
    }
    /// Begins a pass. `last`: there will be no other one.
    pub fn begin_pass(&self, last: bool) -> Result<()> {
        let f = if last { VTCompressionSessionOptionFlags::BeginFinalPass } else { VTCompressionSessionOptionFlags::empty() };
        // SAFETY: valid session; the second parameter is reserved.
        check(unsafe { self.s.begin_pass(f, std::ptr::null_mut()) }, "beginning a pass")
    }
    /// Ends a pass whose frames have all come (`complete`): the times that the encoder wants once more, each from when and how long. Of the last one
    /// nothing is asked.
    pub fn end_pass(&self, last: bool) -> Result<Vec<(CMTime, CMTime)>> {
        let mut more = 0u8;
        // (without a place for its answer the last pass is refused: macOS 27.0.1, -12902)
        // SAFETY: valid session; a valid out pointer.
        check(unsafe { self.s.end_pass(&raw mut more, std::ptr::null_mut()) }, "ending a pass")?;
        if more == 0 || last {
            return Ok(vec![]);
        }
        let (mut n, mut p) = (0, std::ptr::null::<CMTimeRange>());
        // SAFETY: valid session and out pointers.
        check(unsafe { self.s.time_ranges_for_next_pass(NonNull::from(&mut n), NonNull::from(&mut p)) }, "asking what the next pass is about")?;
        if p.is_null() {
            return Ok(vec![]);
        }
        // SAFETY: an array of the session, valid until its next pass ends; it is copied here.
        let v = unsafe { std::slice::from_raw_parts(p, (n as isize).max(0) as usize) };
        Ok(v.iter().map(|r| (r.start, r.duration)).collect())
    }
    /// Blocks until every submitted frame has been delivered.
    pub fn complete(&self) -> Result<()> {
        // SAFETY: valid session; an invalid time means "all frames".
        check(unsafe { self.s.complete_frames(cm_invalid()) }, "finishing the encoder")?;
        // SAFETY: cb lives as long as self.
        let lost = unsafe { (*self.cb).held.lock().flying.len() };
        ensure!(lost == 0, "the video encoder lost {lost} frames");
        Ok(())
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        let mut quiet = gate();
        // SAFETY: the hardware is done with every frame, then the session is invalidated (no more callbacks) and released; only then do the
        // callback state and the source buffers it holds go away.
        unsafe {
            let cb = &*self.cb;
            if !cb.held.lock().flying.is_empty() {
                let r = self.s.complete_frames(cm_invalid());
                if r != 0 {
                    logw!("media", "the encoder did not complete its frames: {}", os_err(r))
                }
            }
            self.s.invalidate();
            ManuallyDrop::drop(&mut self.s);
            let lost = cb.held.lock().flying.len();
            if lost > 0 {
                // the hardware may still read them, and a late callback may still come
                loge!("media", "the encoder never returned {lost} frames; their memory is not reused")
            } else {
                drop(Box::from_raw(self.cb))
            }
        }
        *quiet = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What was measured takes the place of what was assumed in a stream: every value as it is, but for the one that would need a byte more.
    #[test]
    fn measured_light_is_in_the_stream_as_it_is() {
        // an access unit: SEI (mastering display, light level), then a picture
        let unit = |light: [u8; 4]| {
            let mut sei = vec![39 << 1, 1, 137, 24];
            sei.extend([7u8; 24]);
            sei.extend([144, 4]);
            sei.extend(light);
            sei.push(0x80);
            let mut d = (sei.len() as u32).to_be_bytes().to_vec();
            d.extend(&sei);
            d.extend([0, 0, 0, 3, 1 << 1, 1, 0]);
            d
        };
        let assumed = unit(stored(1000.0, 400.0));
        let at = light_places(&assumed);
        assert_eq!(at, [4 + 4 + 24 + 2]);
        let mut higher = 0;
        for max in 1..=10_000u32 {
            for mean in [1u32, 3, 4, 203, 255, 256, 400, 512, 4096] {
                let b = light_bytes(max as f32, mean as f32);
                let mut d = assumed.clone();
                d[at[0]..at[0] + 4].copy_from_slice(&b);
                // a reader finds it there: nothing in it has to be escaped
                assert_eq!(light_places(&d), at, "{max} {mean}");
                assert!(!d[4..].windows(3).any(|w| w[0] == 0 && w[1] == 0 && w[2] < 4) || d[4..at[0] + 5].windows(3).all(|w| w[0] != 0 || w[1] != 0 || w[2] > 3), "{max} {mean}");
                let (a, f) = (u16::from_be_bytes([b[0], b[1]]) as u32, u16::from_be_bytes([b[2], b[3]]) as u32);
                let held = max % 256 == 0 && mean < 4;
                assert_eq!((a, f), (if held { max + 1 } else { max }, mean));
                higher += held as u32;
            }
        }
        assert_eq!(higher, 39 * 2);
        // what is entered is written by the encoder, which escapes it
        let s = WriterSettings { max_cll: 1024.0, max_fall: 2.0, ..Default::default() };
        assert_eq!(light_level(&s), Some([4, 0, 0, 2]));
    }
    /// `out-h264`, `out-hevc`, `out-prores`: on a Mac with a media engine the sessions are the hardware's, of every codec that is said to be (no picture is
    /// encoded here).
    #[test]
    #[ignore = "uses the hardware encoder"]
    fn sessions_are_the_hardwares() {
        struct Nothing;
        impl Output for Nothing {
            fn encoded(&self, _: std::result::Result<Encoded, i32>) {}
        }
        use VideoCodec::*;
        for codec in [H264, Hevc, Hevc10, Hevc42210, Prores422Proxy, Prores422Lt, Prores422, Prores422Hq, Prores4444, Prores4444Xq] {
            for (w, h) in [(1920, 1080), (3840, 2160)] {
                let s = WriterSettings { codec, width: w, height: h, rate: pn_base::FrameRate::new(25, 1), ..Default::default() };
                let e = Encoder::new(&s, Arc::new(Nothing)).unwrap_or_else(|e| panic!("{codec:?} {w}x{h}: {e:#}"));
                assert!(e.hardware, "{codec:?} {w}x{h} is encoded in software");
            }
        }
    }
    /// `out-av1`: whether the system has an encoder of AV1 that a program may open (macOS 27 has a software one among its plug-ins): what it lists, and
    /// whether a session begins at two sizes, in 8 and 10 bits. No picture is encoded. Says what it finds; red where none begins.
    #[test]
    #[ignore = "uses the hardware encoder"]
    fn an_encoder_of_av1_is_there() {
        let mut p: *const CFArray = std::ptr::null();
        // SAFETY: documented call: no options, a valid out pointer, which receives an array of its own.
        let r = unsafe { VTCopyVideoEncoderList(None, NonNull::from(&mut p)) };
        let list = own(p as *mut CFArray).filter(|_| r == 0).expect("a list of encoders");
        // SAFETY: the array holds dictionaries with text keys.
        let list = unsafe { &*(&*list as *const CFArray as *const CFArray<Dict>) };
        for i in 0..list.len() {
            let d = list.get(i).unwrap();
            let text = |k: &str| d.get(&cfstr(k)).map(|v| v.downcast_ref::<CFString>().map_or_else(|| v.downcast_ref::<CFNumber>().and_then(|n| n.as_i64()).map_or_else(|| "?".into(), |n| n.to_string()), |s| s.to_string())).unwrap_or_default();
            let code = text("CodecType").parse::<i64>().map(|c| fourcc_str(c as u32)).unwrap_or_default();
            println!("{code} {} {}", text("EncoderID"), text("EncoderName"));
        }
        unsafe extern "C-unwind" fn nothing(_: *mut c_void, _: *mut c_void, _: i32, _: VTEncodeInfoFlags, _: *mut CMSampleBuffer) {}
        let _turn = Turn::take().unwrap();
        let mut begun = 0;
        for (w, h) in [(1920, 1080), (3840, 2160)] {
            for format in [b"420v", b"x420"] {
                let attrs = pn_gpu::pixel_attributes(fourcc(format), Some((w, h)));
                let mut p: *mut VTCompressionSession = std::ptr::null_mut();
                let _quiet = gate();
                // SAFETY: all references are valid for the call; the callback uses nothing.
                let r = unsafe { VTCompressionSession::create(None, w as i32, h as i32, fourcc(b"av01"), None, Some(attrs.as_opaque()), None, Some(nothing), std::ptr::null_mut(), NonNull::from(&mut p)) };
                let Some(s) = own(p).filter(|_| r == 0) else {
                    println!("av01 {w}x{h} {}: {}", fourcc_str(fourcc(format)), os_err(r));
                    continue;
                };
                // SAFETY: valid session; nothing was submitted to it.
                let (ready, hard) = unsafe { (s.prepare_to_encode_frames(), vt_get_bool(s.as_ref(), kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder)) };
                println!("av01 {w}x{h} {}: prepared {}, hardware {hard:?}", fourcc_str(fourcc(format)), os_err(ready));
                begun += usize::from(ready == 0);
                // SAFETY: the same.
                unsafe { s.invalidate() };
            }
        }
        assert!(begun > 0, "no encoder of AV1 begins");
    }
    /// cm-hdr10-metadata: the display that is chosen, its light and its black are in the payload, in the order and the units of H.265 D.3.28: green, blue, red, white.
    #[test]
    fn the_mastering_display_is_the_one_that_is_chosen() {
        use crate::MasterDisplay::*;
        for (d, xy) in [(P3D65, [13250u16, 34500, 7500, 3000, 34000, 16000]), (Bt2020, [8500, 39850, 6550, 2300, 35400, 14600]), (Bt709, [15000, 30000, 7500, 3000, 32000, 16500])] {
            let s = WriterSettings { master_max: 4000.0, master_min: 0.005, master_display: d, ..Default::default() };
            let b = mastering(&s).unwrap();
            let got: Vec<u16> = b[..16].chunks(2).map(|x| u16::from_be_bytes([x[0], x[1]])).collect();
            assert_eq!(got, [&xy[..], &[15635, 16450]].concat(), "{d:?}");
            assert_eq!((b[16..20].to_vec(), b[20..24].to_vec()), (40_000_000u32.to_be_bytes().to_vec(), 50u32.to_be_bytes().to_vec()));
        }
        assert!(mastering(&WriterSettings { master_max: 0.0, ..Default::default() }).is_none());
    }
    /// What is set is what the session is told: no setting is dropped on the way, none stands for another. (That the encoder keeps to it is
    /// measured on files, with the hardware.)
    #[test]
    fn every_setting_of_the_coding_is_told() {
        let base = WriterSettings { codec: VideoCodec::Hevc10, rate: FrameRate::new(25, 1), bitrate: 0, quality: 0.6, gop_secs: 2.0, all_intra: false, b_frames: true, ..Default::default() };
        let c = coding(&base);
        assert_eq!(c, Coding { intra: false, b_frames: true, key_every: Some((50, 2.0)), rate: RateControl::Quality(0.6f32 as f64) });
        for mbit in [1u64, 8, 45, 400] {
            let c = coding(&WriterSettings { bitrate: mbit * 1_000_000, ..base.clone() });
            assert_eq!(c.rate, RateControl::Average { bits: mbit as i64 * 1_000_000, most_bytes: Some(mbit as i64 * 250_000) }, "{mbit}");
        }
        // an encoder that looks ahead, or comes twice, is told no limit: it would not begin
        for (multi_pass, two_passes) in [(true, false), (false, true), (true, true)] {
            let c = coding(&WriterSettings { bitrate: 8_000_000, multi_pass, two_passes, ..base.clone() });
            assert_eq!(c.rate, RateControl::Average { bits: 8_000_000, most_bytes: None }, "{multi_pass} {two_passes}");
        }
        for (q, want) in [(0.0f32, 0.0), (0.25, 0.25), (1.0, 1.0), (3.0, 1.0), (-1.0, 0.0)] {
            assert_eq!(coding(&WriterSettings { quality: q, ..base.clone() }).rate, RateControl::Quality(want), "{q}");
        }
        assert!(coding(&WriterSettings { all_intra: true, ..base.clone() }).intra);
        assert!(!coding(&WriterSettings { b_frames: false, ..base.clone() }).b_frames);
        assert_eq!(coding(&WriterSettings { gop_secs: 0.5, rate: FrameRate::new(60000, 1001), ..base.clone() }).key_every, Some((30, 0.5)));
        assert_eq!(coding(&WriterSettings { gop_secs: 0.0, ..base.clone() }).key_every, None);
        // constant needs a bit rate, baseline has no B-frames
        let h264 = WriterSettings { codec: VideoCodec::H264, ..base.clone() };
        assert_eq!(coding(&WriterSettings { constant: true, bitrate: 8_000_000, ..base.clone() }).rate, RateControl::Constant { bits: 8_000_000, buffer: 0.5 });
        assert_eq!(coding(&WriterSettings { constant: true, ..base.clone() }).rate, RateControl::Quality(0.6f32 as f64));
        assert!(!coding(&WriterSettings { profile: Profile::Baseline, ..h264.clone() }).b_frames);
        assert!(coding(&WriterSettings { profile: Profile::Main, ..h264.clone() }).b_frames);
        for (p, name) in [(Profile::Baseline, "Baseline"), (Profile::Main, "Main"), (Profile::High, "High"), (Profile::Auto, "High")] {
            for (l, word) in [(0u8, "AutoLevel"), (31, "3_1"), (40, "4_0"), (41, "4_1"), (42, "4_2"), (50, "5_0"), (51, "5_1"), (52, "5_2")] {
                assert_eq!(profile(&WriterSettings { profile: p, level: l, ..h264.clone() }).to_string(), format!("H264_{name}_{word}"));
            }
        }
        for (c, name) in [(VideoCodec::Hevc, "HEVC_Main_AutoLevel"), (VideoCodec::Hevc10, "HEVC_Main10_AutoLevel"), (VideoCodec::Hevc42210, "HEVC_Main42210_AutoLevel")] {
            assert_eq!(profile(&WriterSettings { codec: c, ..base.clone() }).to_string(), name);
        }
    }
    /// Figures of table A-1: what a level holds, and what it does not.
    #[test]
    fn levels_hold_what_they_hold() {
        let of = |w: u32, h: u32, fps: i32, mbit: u64, profile: Profile, level: u8| {
            level_problem(&WriterSettings { codec: VideoCodec::H264, width: w, height: h, rate: FrameRate::new(fps, 1), bitrate: mbit * 1_000_000, profile, level, ..Default::default() })
        };
        for (w, h, fps, level) in [(1280u32, 720u32, 30i32, 31u8), (1920, 1080, 30, 40), (1920, 1080, 60, 42), (3840, 2160, 30, 51), (3840, 2160, 60, 52)] {
            assert_eq!(of(w, h, fps, 0, Profile::High, level), None, "{w} {h} {fps}");
            assert_eq!(of(w, h, fps, 0, Profile::High, 0), None);
            let e = of(w, h, fps * 2, 0, Profile::High, level).unwrap();
            assert!(e.contains(&format!("level {}.{}", level / 10, level % 10)) && e.contains("auto"), "{e}");
        }
        assert!(of(1920, 1080, 60, 0, Profile::High, 41).unwrap().contains("level 4.2 holds them"));
        // 50 Mb/s is for main what 62.5 is for high
        assert_eq!(of(1920, 1080, 25, 62, Profile::High, 41), None);
        assert!(of(1920, 1080, 25, 62, Profile::Main, 41).unwrap().contains("62 Mb/s"));
        assert!(of(8192, 4320, 60, 0, Profile::High, 52).unwrap().contains("H.265"));
        let hevc = WriterSettings { codec: VideoCodec::Hevc10, ..Default::default() };
        assert_eq!(level_problem(&hevc), None);
        assert!(level_problem(&WriterSettings { level: 41, ..hevc.clone() }).unwrap().contains("level is of H.264") && level_problem(&WriterSettings { profile: Profile::Main, ..hevc }).unwrap().contains("profile is of H.264"));
    }
    #[test]
    fn buffers_are_held_until_later_frames_return() {
        let mut h = Held::default();
        let b: Vec<PixelBuffer> = (0..6).map(|_| PixelBuffer::new(64, 64, fourcc(b"420v")).unwrap().freeze()).collect();
        for (i, p) in b.iter().enumerate() {
            h.flying.push((i as i64, p.clone()))
        }
        // out of order, as with B-frames
        for (k, f) in [2, 0, 1].into_iter().enumerate() {
            assert!(h.landed(f).is_none(), "{k}");
            assert!(h.contains(&b[f as usize]))
        }
        let free = h.landed(3).unwrap();
        assert!(std::ptr::eq(free.cf(), b[2].cf()) && !h.contains(&b[2]) && h.contains(&b[3]) && h.contains(&b[5]));
        assert!(h.landed(3).is_none() && h.flying.len() == 2);
    }
}
