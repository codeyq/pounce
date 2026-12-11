//! VideoToolbox decompression: compressed-data buffers, sample buffers and an asynchronous session wrapper.
//!
//! Every submitted frame carries an integer tag; `Sink::frame` is called exactly once per accepted frame, on a VideoToolbox thread
//! (or on the thread that drops the `Decoder` for frames the codec never returned), as long as the sink is there: a decoder does not keep it.
use super::cf::*;
use super::format;
use objc2_core_foundation::*;
use objc2_core_media::*;
use objc2_core_video::{CVImageBuffer, CVPixelBuffer};
use objc2_video_toolbox::*;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::PixelBuffer;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Weak};

// ------------------------------------------------------------------ recycled compressed-data buffers
/// Recycles large allocations: fresh multi-megabyte allocations cost a page fault per 16 KB, which matters at ProRes data rates.
#[derive(Default)]
struct BufPool {
    free: Mutex<(Vec<Vec<u8>>, usize)>,
}
static POOL: BufPool = BufPool { free: Mutex::new((Vec::new(), 0)) };
const POOL_BYTES: usize = 192 << 20;
/// Byte buffer of exactly `len` initialized bytes (contents arbitrary), returned to the pool on drop.
pub struct Data {
    v: Vec<u8>,
    pub len: usize,
}
impl Data {
    pub fn new(len: usize) -> Data {
        let mut v = {
            let mut g = POOL.free.lock();
            let best = g.0.iter().enumerate().filter(|(_, b)| b.len() >= len).min_by_key(|(_, b)| b.len()).map(|(i, b)| (i, b.len()));
            match best {
                Some((i, l)) if l <= len.max(1 << 16) * 4 => {
                    g.1 -= l;
                    g.0.swap_remove(i)
                }
                _ => Vec::new(),
            }
        };
        if v.len() < len {
            v = vec![0; (len + len / 4).next_multiple_of(1 << 14)]
        }
        Data { v, len }
    }
    pub fn from_vec(v: Vec<u8>) -> Data {
        Data { len: v.len(), v }
    }
    pub fn bytes(&self) -> &[u8] {
        &self.v[..self.len]
    }
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.v[..self.len]
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        let v = std::mem::take(&mut self.v);
        if v.is_empty() || v.len() > POOL_BYTES / 4 {
            return;
        }
        let mut g = POOL.free.lock();
        if g.1 + v.len() <= POOL_BYTES && g.0.len() < 96 {
            g.1 += v.len();
            g.0.push(v)
        }
    }
}
unsafe extern "C-unwind" fn free_block(refcon: *mut c_void, _p: NonNull<c_void>, _n: usize) {
    // SAFETY: refcon is the Box<Data> leaked by `SampleBuf::new`; CoreMedia calls this exactly once.
    drop(unsafe { Box::from_raw(refcon as *mut Data) });
}

// ------------------------------------------------------------------ sample buffers
pub struct SampleBuf(pub CFRetained<CMSampleBuffer>);
impl SampleBuf {
    /// One compressed frame. `reset` asks the decoder to forget earlier pictures (random access to a non-IDR sync sample).
    pub fn new(data: Data, fd: &CMFormatDescription, pts: Time, dur: Time, reset: bool) -> Result<SampleBuf> {
        let len = data.len;
        ensure!(len > 0, "empty sample");
        let boxed = Box::into_raw(Box::new(data));
        // SAFETY: boxed is valid; the Vec's heap block is stable while the Box lives.
        let ptr = unsafe { (*boxed).v.as_mut_ptr() } as *mut c_void;
        let src = CMBlockBufferCustomBlockSource {
            version: kCMBlockBufferCustomBlockSourceVersion,
            AllocateBlock: None,
            FreeBlock: Some(free_block),
            refCon: boxed as *mut c_void,
        };
        let mut bb: *mut CMBlockBuffer = std::ptr::null_mut();
        // SAFETY: ptr/len describe the boxed buffer, released through free_block; out pointer valid.
        let r = unsafe { CMBlockBuffer::create_with_memory_block(None, ptr, len, None, &src, 0, len, 0, NonNull::from(&mut bb)) };
        let Some(bb) = own(bb).filter(|_| r == 0) else {
            // SAFETY: on failure CoreMedia does not take ownership of the block.
            drop(unsafe { Box::from_raw(boxed) });
            bail!("CMBlockBuffer: {}", os_err(r));
        };
        let t = CMSampleTimingInfo { duration: to_cm(dur), presentationTimeStamp: to_cm(pts), decodeTimeStamp: cm_invalid() };
        let mut sb: *mut CMSampleBuffer = std::ptr::null_mut();
        // SAFETY: one sample, one timing entry, one size entry.
        let r = unsafe { CMSampleBuffer::create_ready(None, Some(&bb), Some(fd), 1, 1, &t, 1, &len, NonNull::from(&mut sb)) };
        check(r, "CMSampleBufferCreateReady")?;
        let sb = own(sb).context("no sample buffer")?;
        if reset {
            // SAFETY: attaching a CFBoolean under a documented key.
            unsafe {
                CMSetAttachment(
                    &sb,
                    kCMSampleBufferAttachmentKey_ResetDecoderBeforeDecoding,
                    Some(cfbool(true)),
                    kCMAttachmentMode_ShouldPropagate,
                )
            };
        }
        Ok(SampleBuf(sb))
    }
}

// ------------------------------------------------------------------ session
pub trait Sink: Send + Sync {
    /// status is 0 when an image was produced.
    fn frame(&self, tag: u64, image: Option<PixelBuffer>, status: i32);
}
/// What the system said.
#[derive(Debug)]
pub struct Status(pub i32);
impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&os_err(self.0))
    }
}
impl std::error::Error for Status {}
/// Status reported for frames whose session died before returning them.
pub const LOST: i32 = -12903;
struct Cb {
    /// Not kept: a decoder that takes long to end, or never does, holds no tables and no open file.
    sink: Weak<dyn Sink>,
    /// Frames the codec has and did not give back.
    out: Mutex<Vec<u64>>,
    /// Of a recording of both eyes: 1 the left, 2 the right one; 0 = the picture that everybody gets.
    eye: u8,
    #[cfg(debug_assertions)]
    hardware: std::sync::atomic::AtomicBool,
}
unsafe extern "C-unwind" fn on_frame(
    refcon: *mut c_void,
    frame: *mut c_void,
    status: i32,
    info: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _pts: CMTime,
    _dur: CMTime,
) {
    // SAFETY: refcon is the Arc<Cb> kept alive by the Decoder until the session is invalidated and drained.
    let cb = unsafe { &*(refcon as *const Cb) };
    came(cb, frame as u64, status, info, || {
        NonNull::new(image).map(|p| {
            // SAFETY: a decoded image buffer is always a CVPixelBuffer that the decoder has finished; retain our own reference.
            unsafe { PixelBuffer::from_cf(CFRetained::retain(p.cast::<CVPixelBuffer>())) }
        })
    })
}
/// The same where a frame is both eyes: one of them is wanted.
unsafe extern "C-unwind" fn on_eyes(refcon: *mut c_void, frame: *mut c_void, status: i32, info: VTDecodeInfoFlags, group: *mut CMTaggedBufferGroup, _pts: CMTime, _dur: CMTime) {
    // SAFETY: as of `on_frame`.
    let cb = unsafe { &*(refcon as *const Cb) };
    came(cb, frame as u64, status, info, || {
        // SAFETY: valid for the duration of the callback; the buffer that is taken is retained.
        unsafe {
            let g = NonNull::new(group)?;
            let right = cb.eye & 3 == 2;
            let of = |tag: CMTag| g.as_ref().cv_pixel_buffer_for_tag(tag, std::ptr::null_mut());
            // by the eye, where the stream says it; else by the layer, the first of which is the left one unless the file says otherwise
            let layer = (right != (cb.eye & CROSSED != 0)) as i64;
            of(if right { kCMTagStereoRightEye } else { kCMTagStereoLeftEye }).or_else(|| of(CMTag::with_s_int64_value(CMTagCategory::VideoLayerID, layer))).map(|b| PixelBuffer::from_cf(b))
        }
    })
}
fn came(cb: &Cb, tag: u64, status: i32, info: VTDecodeInfoFlags, image: impl FnOnce() -> Option<PixelBuffer>) {
    #[cfg(debug_assertions)]
    crate::inject::note(status, cb.hardware.load(std::sync::atomic::Ordering::Relaxed));
    {
        let mut o = cb.out.lock();
        match o.iter().position(|t| *t == tag) {
            Some(i) => {
                o.swap_remove(i);
            }
            None => return,
        }
    }
    let Some(sink) = cb.sink.upgrade() else { return };
    let img = if status == 0 { image() } else { None };
    let status = if status == 0 && img.is_none() && info.contains(VTDecodeInfoFlags::FrameDropped) {
        kVTVideoDecoderReferenceMissingErr
    } else {
        status
    };
    // unwinding into VideoToolbox would abort
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| sink.frame(tag, img, status)))).is_err() {
        loge!("media", "internal error while delivering a frame")
    }
}

/// With an eye: the first layer of the stream is the right one.
pub const CROSSED: u8 = 4;
#[derive(Copy, Clone, Debug, Default)]
pub struct Options {
    /// Interactive work: let the system prioritize this session.
    pub realtime: bool,
    /// Reduced-resolution decode target.
    pub reduced: Option<(u32, u32)>,
    /// ProRes RAW: ask for the Bayer mosaic instead of developed RGB.
    pub raw: bool,
    /// Of a recording of both eyes: 1 the left, 2 the right one; 0 = the picture that everybody gets.
    pub eye: u8,
}
pub struct Decoder {
    s: CFRetained<VTDecompressionSession>,
    cb: *const Cb,
    pub hardware: bool,
    pub native: bool,
    pub reduced: bool,
    /// One picture after the other.
    alone: bool,
}
// SAFETY: VTDecompressionSession is thread-safe for decode/wait/invalidate; Cb is Sync.
unsafe impl Send for Decoder {}
impl Decoder {
    /// `format`: output pixel format.
    pub fn new(fd: &CMFormatDescription, format: u32, o: Options, sink: Arc<dyn Sink>) -> Result<Decoder> {
        let attrs = pn_gpu::pixel_attributes(format, o.reduced);
        // SAFETY: constant keys exported by VideoToolbox.
        let spec = unsafe { dict(&[(kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder, cfbool(true))]) };
        let cb = Arc::into_raw(Arc::new(Cb {
            sink: Arc::downgrade(&sink),
            out: Mutex::default(),
            eye: o.eye,
            #[cfg(debug_assertions)]
            hardware: Default::default(),
        }));
        let rec = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(on_frame),
            decompressionOutputRefCon: cb as *mut c_void,
        };
        let mut out: *mut VTDecompressionSession = std::ptr::null_mut();
        // SAFETY: all references are valid for the call; the callback record is copied.
        let r = unsafe {
            VTDecompressionSession::create(None, fd, Some(untyped(&spec)), Some(attrs.as_opaque()), &rec, NonNull::from(&mut out))
        };
        let Some(s) = own(out).filter(|_| r == 0) else {
            // SAFETY: the session was not created, nobody else holds cb.
            drop(unsafe { Arc::from_raw(cb) });
            #[cfg(debug_assertions)]
            crate::inject::note(r, true);
            return Err(AnyError::from(Status(r)).context("cannot create a decoder"));
        };
        // (HEVC with alpha: several pictures at once, and one in some ten thousand is the picture before it, on a Mac that has much to do)
        let mut d = Decoder { s, cb, hardware: false, native: false, reduced: false, alone: format == pn_gpu::fourcc(b"v0a8") };
        let p: &VTSession = d.s.as_ref();
        // SAFETY: constant keys exported by VideoToolbox.
        unsafe {
            vt_set(p, kVTDecompressionPropertyKey_RealTime, cfbool(o.realtime));
            vt_set(p, kVTDecompressionPropertyKey_PropagatePerFrameHDRDisplayMetadata, cfbool(false));
            if let Some((w, h)) = o.reduced {
                let (w, h) = (cfnum32(w as i32), cfnum32(h as i32));
                let v = dict(&[(kVTDecompressionResolutionKey_Width, w.as_ref()), (kVTDecompressionResolutionKey_Height, h.as_ref())]);
                d.reduced = vt_set(p, kVTDecompressionPropertyKey_ReducedResolutionDecode, v.as_ref()) == 0;
            }
            if o.raw {
                vt_set(p, kVTDecompressionPropertyKey_RequestRAWOutput, cfbool(true));
            }
            if o.eye > 0 {
                // both layers: which of them is which eye the stream says
                let ids = CFArray::from_retained_objects(&[cfnum32(0), cfnum32(1)]);
                let set = vt_set(p, kVTDecompressionPropertyKey_RequestedMVHEVCVideoLayerIDs, ids.as_opaque().as_ref());
                let call = d.s.set_multi_image_callback(Some(on_eyes), cb as *mut c_void);
                if set != 0 || call != 0 {
                    return Err(AnyError::from(Status(if set != 0 { set } else { call })).context("this Mac does not decode both eyes of it"));
                }
            }
            d.hardware = vt_get_bool(p, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder).unwrap_or(false);
            d.native = vt_get_bool(p, kVTDecompressionPropertyKey_PixelBufferPoolIsShared).unwrap_or(false);
        }
        #[cfg(debug_assertions)]
        {
            // SAFETY: cb lives as long as d.
            unsafe { &*d.cb }.hardware.store(d.hardware, std::sync::atomic::Ordering::Relaxed);
            crate::inject::count(d.hardware, 1);
        }
        Ok(d)
    }
    /// Asynchronous decode; on error the sink is NOT called for this tag.
    pub fn decode(&self, sample: &SampleBuf, tag: u64, output: bool) -> std::result::Result<(), i32> {
        let mut flags = if self.alone { VTDecodeFrameFlags(0) } else { VTDecodeFrameFlags::Frame_EnableAsynchronousDecompression };
        if !output {
            flags |= VTDecodeFrameFlags::Frame_DoNotOutputFrame
        }
        // SAFETY: cb lives as long as self.
        let cb = unsafe { &*self.cb };
        cb.out.lock().push(tag);
        #[cfg(test)]
        if tests::WEDGED.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        let mut info = VTDecodeInfoFlags(0);
        // SAFETY: valid session and sample; the tag is passed by value as an opaque pointer.
        let r = unsafe { self.s.decode_frame(&sample.0, flags, tag as *mut c_void, &mut info) };
        if r != 0 {
            #[cfg(debug_assertions)]
            crate::inject::note(r, self.hardware);
            let mut o = cb.out.lock();
            // the callback may already have consumed the tag on some codecs that report errors both ways
            match o.iter().position(|t| *t == tag) {
                Some(i) => {
                    o.swap_remove(i);
                }
                None => return Ok(()),
            }
            return Err(r);
        }
        Ok(())
    }
    /// Frames are with the codec: whoever drops the decoder waits for them.
    pub fn owes(&self) -> bool {
        // SAFETY: cb lives as long as self.
        !unsafe { &*self.cb }.out.lock().is_empty()
    }
    pub fn accepts(&self, fd: &CMFormatDescription) -> bool {
        // SAFETY: valid objects.
        unsafe { self.s.can_accept_format_description(fd) }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        #[cfg(debug_assertions)]
        crate::inject::count(self.hardware, -1);
        #[cfg(test)]
        tests::stuck();
        // SAFETY: drained and invalidated before the callback state is released.
        unsafe {
            self.s.wait_for_asynchronous_frames();
            self.s.invalidate();
            let cb = Arc::from_raw(self.cb);
            let lost = std::mem::take(&mut *cb.out.lock());
            if lost.is_empty() {
                return;
            }
            // a frame never came back: keep the state alive in case a late callback arrives
            if let Some(sink) = cb.sink.upgrade() {
                for t in lost {
                    sink.frame(t, None, LOST)
                }
            }
            std::mem::forget(cb);
        }
    }
}

/// Whether the decoder that the system has takes this picture, which needs no other. None: it has no decoder, or does not say; `sure`: whatever it
/// says but a picture is a no.
pub fn takes(fd: &CMFormatDescription, format: u32, sample: &SampleBuf, sure: bool) -> Option<bool> {
    struct One(Mutex<Option<bool>>, bool);
    impl Sink for One {
        fn frame(&self, _tag: u64, image: Option<PixelBuffer>, status: i32) {
            *self.0.lock() = (self.1 || status == 0 || status == kVTVideoDecoderBadDataErr || status == BAD_DATA).then_some(image.is_some());
        }
    }
    let no = sure.then_some(false);
    let sink = Arc::new(One(Mutex::new(no), sure));
    let Ok(d) = Decoder::new(fd, format, Options::default(), sink.clone()) else { return no };
    if d.decode(sample, 0, true).is_err() {
        return no;
    }
    // it waits for what it was given
    drop(d);
    let v = *sink.0.lock();
    v
}
/// What the decoders that are none of VideoToolbox's own say of data that makes no sense to them.
const BAD_DATA: i32 = -8969;
/// Open and close one decoder per common codec: the first session of a process starts the system's media services (about 50 ms), the first
/// of each codec loads that codec (5 to 13 ms).
pub fn warm_up() {
    struct Nobody;
    impl Sink for Nobody {
        fn frame(&self, _tag: u64, _image: Option<PixelBuffer>, _status: i32) {}
    }
    // parameter sets of 1280x720 High and Main 10 streams
    const AVCC: &[u8] = b"\x01\x64\0\x1f\xff\xe1\0\x0b\x27\x64\0\x1f\xac\x56\x50\x14\x01\x6e\x40\x01\0\x04\x28\xee\x3c\xb0\xfd\xf8\xf8\0";
    const HVCC: &[u8] = &[
        1, 2, 0x20, 0, 0, 0, 0xb0, 0, 0, 0, 0, 0, 0x5d, 0xf0, 0, 0xfc, 0xfd, 0xfa, 0xfa, 0, 0, 0x0f, 3, 0xa0, 0, 1, 0, 0x18, 0x40, 1, 0x0c,
        1, 0xff, 0xff, 2, 0x20, 0, 0, 3, 0, 0xb0, 0, 0, 3, 0, 0, 3, 0, 0x5d, 0x17, 2, 0x40, 0xa1, 0, 1, 0, 0x2a, 0x42, 1, 1, 2, 0x20, 0, 0,
        3, 0, 0xb0, 0, 0, 3, 0, 0, 3, 0, 0x5d, 0xa0, 2, 0x80, 0x80, 0x2d, 0x13, 0x62, 5, 0xee, 0x45, 0x91, 0x4b, 0xff, 0x2e, 0x7f, 0x13,
        0xfa, 0xc0, 0x5a, 0x81, 1, 1, 1, 0, 0x40, 0xa2, 0, 1, 0, 7, 0x44, 1, 0xc0, 0x72, 0xf4, 0x53, 0x64,
    ];
    for (codec, format, atoms) in
        [(b"hvc1", b"x420", &[("hvcC", HVCC)][..]), (b"avc1", b"420v", &[("avcC", AVCC)]), (b"apch", b"sv22", &[])]
    {
        let open = format::describe(pn_gpu::fourcc(codec), 1280, 720, atoms, false)
            .and_then(|fd| Decoder::new(&fd, pn_gpu::fourcc(format), Options { realtime: true, ..Default::default() }, Arc::new(Nobody)));
        if let Err(e) = open {
            logd!("media", "warming up: {e:#}")
        }
    }
}

// ------------------------------------------------------------------ codec availability
pub fn hardware_supported(codec: u32) -> bool {
    // SAFETY: pure query.
    unsafe { VTIsHardwareDecodeSupported(codec) }
}
/// VP9/AV1 supplemental decoders.
pub fn register_supplemental() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: documented to be callable any time.
        unsafe {
            VTRegisterSupplementalVideoDecoderIfAvailable(kCMVideoCodecType_VP9);
            VTRegisterSupplementalVideoDecoderIfAvailable(kCMVideoCodecType_AV1);
        }
    });
}
/// Professional video formats (ProRes RAW, AVC-Intra, DNxHD, third-party decoders). Costs about 40 ms, so only for codecs that need it.
pub fn register_professional() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _p = perf::scope("media.register_professional");
        // SAFETY: documented to be callable any time, once per process.
        unsafe { VTRegisterProfessionalVideoWorkflowVideoDecoders() }
    });
}
/// Make the decoder for a codec available.
pub fn register_for(codec: &str) {
    match codec {
        "h264" | "hevc" | "prores_422_proxy" | "prores_422_lt" | "prores_422" | "prores_422_hq" | "prores_4444" | "prores_4444_xq"
        | "mjpeg" | "mpeg4" => {}
        "av1" | "vp9" => register_supplemental(),
        _ => {
            register_supplemental();
            register_professional()
        }
    }
}

#[cfg(test)]
pub mod tests {
    /// Decoders take work and never give it back.
    pub static WEDGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// So many decoders, the next ones, do not come to an end until this is zero again.
    pub static STUCK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static HANG: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    pub fn stuck() {
        use std::sync::atomic::Ordering::SeqCst;
        if STUCK.load(SeqCst) == 0 || HANG.fetch_add(1, SeqCst) >= STUCK.load(SeqCst) {
            return;
        }
        while STUCK.load(SeqCst) > 0 {
            std::thread::sleep(std::time::Duration::from_millis(2))
        }
    }
    pub fn hold(decoders: usize) {
        HANG.store(0, std::sync::atomic::Ordering::SeqCst);
        STUCK.store(decoders, std::sync::atomic::Ordering::SeqCst)
    }
    /// A decoder keeps nothing of its source, whenever its end comes.
    #[test]
    fn decoders_keep_nothing() {
        use super::*;
        struct Nobody;
        impl Sink for Nobody {
            fn frame(&self, _: u64, _: Option<PixelBuffer>, _: i32) {}
        }
        let fd = format::describe(pn_gpu::fourcc(b"apch"), 1280, 720, &[], false).unwrap();
        let sink = Arc::new(Nobody);
        let d = Decoder::new(&fd, pn_gpu::fourcc(b"sv22"), Options::default(), sink.clone()).unwrap();
        assert_eq!((Arc::strong_count(&sink), d.owes()), (1, false));
        drop(sink);
        drop(d);
    }
}
