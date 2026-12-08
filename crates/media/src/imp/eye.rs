//! Pictures of the screen, of a window and of a camera as they come (ScreenCaptureKit, which is loaded when it is first asked for, and AVFoundation), with the host
//! time at which each was there; and the sound of the system. Nothing here asks the person anything but what says so; nothing is opened by looking.
use crate::PixelBuffer;
use crate::capture::{Format, OnPicture, OnSound, Permission, Picture, Seen};
use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, ClassType, DefinedClass, define_class, msg_send};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::CVPixelBuffer;
use parking_lot::Mutex;
use pn_base::{Context, Result, bail, ensure, sys};
use std::ffi::{CStr, c_void};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const KIT: &CStr = c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit";
type Obj = *mut AnyObject;
/// A class of ScreenCaptureKit.
fn kit(name: &CStr) -> Result<&'static AnyClass> {
    sys::lazy::symbol(KIT, c"SCStreamErrorDomain").context("this macOS cannot record the screen")?;
    AnyClass::get(name).with_context(|| format!("this macOS has no {}", name.to_string_lossy()))
}
fn av(name: &CStr) -> Result<&'static AnyClass> {
    AnyClass::get(name).with_context(|| format!("this macOS has no {}", name.to_string_lossy()))
}
unsafe extern "C" {
    fn CMSampleBufferGetImageBuffer(s: *const c_void) -> *mut CVPixelBuffer;
    fn CMSampleBufferGetPresentationTimeStamp(s: *const c_void) -> CMTime;
    fn CMSampleBufferGetNumSamples(s: *const c_void) -> isize;
    fn CMSampleBufferGetFormatDescription(s: *const c_void) -> *const c_void;
    fn CMAudioFormatDescriptionGetStreamBasicDescription(d: *const c_void) -> *const Asbd;
    fn CMSampleBufferCopyPCMDataIntoAudioBufferList(s: *const c_void, at: i32, n: i32, list: *mut c_void) -> i32;
    fn CMClockGetHostTimeClock() -> *const c_void;
    fn CMSyncConvertTime(t: CMTime, from: *const c_void, to: *const c_void) -> CMTime;
    fn CMTimeGetSeconds(t: CMTime) -> f64;
    fn dispatch_queue_create(label: *const std::ffi::c_char, attr: *const c_void) -> Obj;
    fn CGGetActiveDisplayList(n: u32, out: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayPixelsWide(d: u32) -> usize;
    fn CGDisplayPixelsHigh(d: u32) -> usize;
    fn CGDisplayIsMain(d: u32) -> u32;
    static kCGDisplayStreamYCbCrMatrix_ITU_R_709_2: &'static CFString;
    static kCGColorSpaceITUR_709: &'static CFString;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}
/// The head of AudioStreamBasicDescription (CoreAudioBaseTypes.h).
#[repr(C)]
struct Asbd {
    rate: f64,
    format: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
/// Host time of a sample, ns.
fn host_ns(t: CMTime) -> Option<u64> {
    // SAFETY: a value in, a number out.
    let s = unsafe { CMTimeGetSeconds(t) };
    (s.is_finite() && s > 0.0).then_some((s * 1e9) as u64)
}
fn text(o: Obj) -> String {
    if o.is_null() {
        return String::new();
    }
    // SAFETY: an NSString, which a CFString is.
    unsafe { (*(o as *const CFString)).to_string() }
}
/// What an error says; None: there is none.
pub(super) fn error_of(e: Obj) -> Option<String> {
    (!e.is_null()).then(|| error(e))
}
fn error(e: Obj) -> String {
    if e.is_null() {
        return "it ended".into();
    }
    // SAFETY: an NSError.
    unsafe {
        let d: Obj = msg_send![e, localizedDescription];
        text(d)
    }
}
// ------------------------------------------------------------------ looking
/// Displays, which need nobody's word to be listed.
pub fn displays() -> Vec<Seen> {
    let mut ids = [0u32; 16];
    let mut n = 0u32;
    // SAFETY: room for as many as are said.
    unsafe {
        if CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) != 0 {
            return vec![];
        }
        ids[..n as usize]
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let (w, h) = (CGDisplayPixelsWide(*d), CGDisplayPixelsHigh(*d));
                Seen { id: format!("display:{d}"), name: format!("Display {} ({w} x {h})", i + 1), width: w as u32, height: h as u32, main: CGDisplayIsMain(*d) != 0, ..Default::default() }
            })
            .collect()
    }
}
/// Whether the screen may be recorded; asks nobody. (Not by what Cargo starts, nor a camera: `person::devices`.)
pub fn may_see_screen() -> bool {
    // SAFETY: no arguments.
    pn_base::person::devices() && unsafe { CGPreflightScreenCaptureAccess() }
}
/// Asks the person (a dialogue of macOS).
pub fn ask_for_screen() -> bool {
    // SAFETY: no arguments.
    pn_base::person::devices() && unsafe { CGRequestScreenCaptureAccess() }
}
fn content() -> Result<Retained<AnyObject>> {
    let c = kit(c"SCShareableContent")?;
    let (tx, rx) = std::sync::mpsc::channel();
    let got = RcBlock::new(move |o: Obj, e: Obj| {
        // SAFETY: kept beyond the call.
        let r = unsafe { Retained::retain(o) }.ok_or_else(|| error(e));
        let _ = tx.send(r.map(Sendable));
    });
    // SAFETY: a class method with a block, which is copied.
    let () = unsafe { msg_send![c, getShareableContentExcludingDesktopWindows: Bool::YES, onScreenWindowsOnly: Bool::YES, completionHandler: &*got] };
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(o)) => Ok(o.0),
        Ok(Err(e)) => bail!("the screen cannot be recorded: {e}"),
        Err(_) => bail!("the screen cannot be recorded: macOS does not answer"),
    }
}
struct Sendable(Retained<AnyObject>);
// SAFETY: objects of ScreenCaptureKit and AVFoundation that are immutable or made for several threads.
unsafe impl Send for Sendable {}
// SAFETY: as above.
unsafe impl Sync for Sendable {}
fn items(a: Obj) -> Vec<Obj> {
    if a.is_null() {
        return vec![];
    }
    // SAFETY: an NSArray, which its caller holds.
    unsafe {
        let n: usize = msg_send![a, count];
        (0..n).map(|i| msg_send![a, objectAtIndex: i]).collect()
    }
}
/// Windows of other programs; only where the screen may be recorded.
pub fn windows() -> Result<Vec<Seen>> {
    ensure!(may_see_screen(), "macOS has not been asked whether Pounce may record the screen");
    let c = content()?;
    autoreleasepool(|_| {
        // SAFETY: documented properties.
        unsafe {
            let all: Obj = msg_send![&*c, windows];
            let mut v = vec![];
            for w in items(all) {
                let id: u32 = msg_send![w, windowID];
                let layer: isize = msg_send![w, windowLayer];
                let title: Obj = msg_send![w, title];
                let app: Obj = msg_send![w, owningApplication];
                let name: Obj = if app.is_null() { std::ptr::null_mut() } else { msg_send![app, applicationName] };
                let f: objc2_core_foundation::CGRect = msg_send![w, frame];
                if layer == 0 && f.size.width >= 64.0 && f.size.height >= 64.0 {
                    v.push(Seen { id: format!("window:{id}"), name: format!("{} · {}", text(name), text(title)), width: f.size.width as u32, height: f.size.height as u32, ..Default::default() })
                }
            }
            Ok(v)
        }
    })
}
fn media(kind: &str) -> CFRetained<CFString> {
    CFString::from_str(kind)
}
/// Cameras that are connected.
pub fn cameras() -> Vec<Seen> {
    if !pn_base::person::devices() {
        return vec![];
    }
    let Ok(c) = av(c"AVCaptureDevice") else { return vec![] };
    let m = media("vide");
    autoreleasepool(|_| {
        // SAFETY: a class method with an NSString; an array of devices.
        unsafe {
            let o: &AnyObject = m.as_ref();
            let all: Obj = msg_send![c, devicesWithMediaType: o];
            items(all)
                .into_iter()
                .map(|d| {
                    let (id, name): (Obj, Obj) = (msg_send![d, uniqueID], msg_send![d, localizedName]);
                    // ('bltn': of this Mac)
                    let kind: u32 = msg_send![d, transportType];
                    let f = formats(d);
                    let (width, height) = f.iter().map(|f| (f.width, f.height)).max_by_key(|x| x.0 * x.1).unwrap_or_default();
                    Seen { id: format!("camera:{}", text(id)), name: text(name), width, height, external: kind != u32::from_be_bytes(*b"bltn"), formats: f, ..Default::default() }
                })
                .collect()
        }
    })
}
/// Rates of pictures that a recording has: those of films and of television (SMPTE ST 428-21, ST 12-1).
pub const RATES: [(i32, i32); 8] = [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1)];
/// The sizes of a device, each with the rates of `RATES` that it gives.
unsafe fn formats(d: Obj) -> Vec<Format> {
    let mut out: Vec<Format> = vec![];
    // SAFETY: (of the caller) a device; its formats and their ranges are read as AVFoundation declares them.
    unsafe {
        let all: Obj = msg_send![d, formats];
        for f in items(all) {
            let fd: *const c_void = msg_send![f, formatDescription];
            if fd.is_null() {
                continue;
            }
            let dim = CMVideoFormatDescriptionGetDimensions(fd);
            let (w, h) = (dim.0.max(0) as u32 & !1, dim.1.max(0) as u32 & !1);
            let ranges: Obj = msg_send![f, videoSupportedFrameRateRanges];
            let mut rates = vec![];
            for r in items(ranges) {
                let (lo, hi): (f64, f64) = (msg_send![r, minFrameRate], msg_send![r, maxFrameRate]);
                rates.extend(RATES.iter().map(|x| x.0 as f64 / x.1 as f64).filter(|x| *x >= lo - 0.01 && *x <= hi + 0.01))
            }
            match out.iter_mut().find(|o| (o.width, o.height) == (w, h)) {
                Some(o) => o.rates.extend(rates),
                None if w > 0 && h > 0 => out.push(Format { width: w, height: h, rates }),
                None => {}
            }
        }
    }
    for o in &mut out {
        o.rates.sort_by(f64::total_cmp);
        o.rates.dedup_by(|a, b| (*a - *b).abs() < 0.001)
    }
    out.retain(|o| !o.rates.is_empty());
    out.sort_by_key(|o| std::cmp::Reverse(o.width * o.height));
    out
}
/// What macOS says of a camera; asks nobody.
pub fn camera_permission() -> Permission {
    if !pn_base::person::devices() {
        return Permission::NotTheApp;
    }
    let Ok(c) = av(c"AVCaptureDevice") else { return Permission::NotTheApp };
    let m = media("vide");
    let o: &AnyObject = m.as_ref();
    // SAFETY: a class method with an NSString that returns an NSInteger.
    let s: isize = unsafe { msg_send![c, authorizationStatusForMediaType: o] };
    let key = CFString::from_static_str("NSCameraUsageDescription");
    let says = objc2_core_foundation::CFBundle::main_bundle().is_some_and(|b| b.value_for_info_dictionary_key(Some(&key)).is_some());
    match s {
        3 => Permission::Granted,
        1 | 2 => Permission::Denied,
        _ if !says => Permission::NotTheApp,
        _ => Permission::Undetermined,
    }
}
/// Asks the person; the answer is had by asking again what macOS says.
pub fn ask_for_camera() {
    if camera_permission() != Permission::Undetermined {
        return;
    }
    let Ok(c) = av(c"AVCaptureDevice") else { return };
    let m = media("vide");
    let o: &AnyObject = m.as_ref();
    let done = RcBlock::new(|_: Bool| {});
    // SAFETY: a class method with an NSString and a block, which is copied.
    let () = unsafe { msg_send![c, requestAccessForMediaType: o, completionHandler: &*done] };
}
// ------------------------------------------------------------------ what comes
struct Ivars {
    on: OnPicture,
    sound: Option<OnSound>,
    ended: Arc<Mutex<Option<String>>>,
    /// Clock of the session that the times are of; null: that of the host.
    clock: std::sync::atomic::AtomicPtr<c_void>,
    stop: AtomicBool,
    buf: Mutex<Vec<f32>>,
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements and it does not implement Drop.
    #[unsafe(super = NSObject)]
    #[name = "PounceEye"]
    #[ivars = Ivars]
    struct Eye;

    impl Eye {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn screen(&self, _s: &AnyObject, b: &CMSampleBuffer, kind: isize) {
            // 0: the screen, 1: the sound of the system (SCStreamOutputType)
            if kind == 0 { self.picture(b) } else if kind == 1 { self.heard(b) }
        }
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _s: &AnyObject, e: *mut AnyObject) {
            *self.ivars().ended.lock() = Some(error(e));
        }
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn camera(&self, _o: &AnyObject, b: &CMSampleBuffer, _c: &AnyObject) {
            self.picture(b)
        }
    }
);
impl Eye {
    fn new(on: OnPicture, sound: Option<OnSound>, ended: Arc<Mutex<Option<String>>>) -> Retained<Eye> {
        let this = Eye::alloc().set_ivars(Ivars { on, sound, ended, clock: Default::default(), stop: AtomicBool::new(false), buf: Mutex::default() });
        // SAFETY: the designated initialiser of NSObject.
        unsafe { msg_send![super(this), init] }
    }
    fn picture(&self, b: &CMSampleBuffer) {
        let v = self.ivars();
        if v.stop.load(Ordering::Acquire) {
            return;
        }
        let p: *const c_void = (b as *const CMSampleBuffer).cast();
        // SAFETY: a live sample buffer; the image is kept beyond the call.
        unsafe {
            let Some(img) = NonNull::new(CMSampleBufferGetImageBuffer(p)) else { return };
            let mut t = CMSampleBufferGetPresentationTimeStamp(p);
            let clock = v.clock.load(Ordering::Acquire);
            if !clock.is_null() {
                t = CMSyncConvertTime(t, clock, CMClockGetHostTimeClock())
            }
            let Some(host) = host_ns(t) else { return };
            // (the system gives out another buffer for the next picture: this one is not written any more while it is kept)
            let pixels = PixelBuffer::from_cf(CFRetained::retain(img));
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (v.on)(Picture { host, pixels, timecode: None })));
        }
    }
    fn heard(&self, b: &CMSampleBuffer) {
        let v = self.ivars();
        let Some(f) = v.sound.as_ref().filter(|_| !v.stop.load(Ordering::Acquire)) else { return };
        let p: *const c_void = (b as *const CMSampleBuffer).cast();
        // SAFETY: a live sample buffer; the list has room for its channels, which are 32-bit floats one after the other (what the stream was set to).
        unsafe {
            let n = CMSampleBufferGetNumSamples(p).max(0) as usize;
            let d = CMSampleBufferGetFormatDescription(p);
            let Some(host) = host_ns(CMSampleBufferGetPresentationTimeStamp(p)).filter(|_| n > 0 && n < 1 << 20 && !d.is_null()) else { return };
            let a = CMAudioFormatDescriptionGetStreamBasicDescription(d);
            // 1: floats, 32: channels apart (kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved)
            if a.is_null() || (*a).bits != 32 || (*a).flags & 1 == 0 || !(1..=8).contains(&(*a).channels) {
                return;
            }
            let (ch, apart) = ((*a).channels as usize, (*a).flags & 32 != 0);
            let lists = if apart { ch } else { 1 };
            let mut data = vec![0f32; n * ch];
            // AudioBufferList: a count, then (channels, bytes, pointer) each
            let mut list = vec![0u64; 1 + 2 * lists];
            *(list.as_mut_ptr() as *mut u32) = lists as u32;
            for i in 0..lists {
                let at = list.as_mut_ptr().add(1 + 2 * i) as *mut u32;
                at.write(if apart { 1 } else { ch as u32 });
                at.add(1).write((n * 4 * if apart { 1 } else { ch }) as u32);
                (at.add(2) as *mut *mut f32).write(data.as_mut_ptr().add(i * n));
            }
            if CMSampleBufferCopyPCMDataIntoAudioBufferList(p, 0, n as i32, list.as_mut_ptr().cast()) != 0 {
                return;
            }
            let mut out = v.buf.lock();
            out.clear();
            for i in 0..n {
                for c in 0..2 {
                    let c = c.min(ch - 1);
                    out.push(if apart { data[c * n + i] } else { data[i * ch + c] })
                }
            }
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&out, host)));
        }
    }
}
fn queue() -> Obj {
    // SAFETY: a valid C string; a serial queue.
    unsafe { dispatch_queue_create(c"pounce.capture".as_ptr(), std::ptr::null()) }
}
/// Something that comes. Ends when dropped.
pub struct Stream {
    of: Sendable,
    eye: Retained<Eye>,
    camera: bool,
    ended: Arc<Mutex<Option<String>>>,
    pub size: (u32, u32),
}
// SAFETY: the objects are made for several threads; the eye's own state is.
unsafe impl Send for Stream {}
impl Stream {
    /// Why nothing comes any more.
    pub fn ended(&self) -> Option<String> {
        self.ended.lock().clone()
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.eye.ivars().stop.store(true, Ordering::Release);
        autoreleasepool(|_| {
            // SAFETY: documented API; the block is copied.
            unsafe {
                if self.camera {
                    let () = msg_send![&*self.of.0, stopRunning];
                } else {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let done = RcBlock::new(move |_: Obj| _ = tx.send(()));
                    let () = msg_send![&*self.of.0, stopCaptureWithCompletionHandler: &*done];
                    let _ = rx.recv_timeout(Duration::from_secs(5));
                }
            }
        })
    }
}
/// A display or a window, with the sound of the system when it is asked for.
pub fn screen(id: &str, rate: f64, on: OnPicture, sound: Option<OnSound>) -> Result<Stream> {
    ensure!(may_see_screen(), "Pounce may not record the screen: System Settings › Privacy & Security › Screen & System Audio Recording");
    let (kind, n) = id.split_once(':').context("display:<id> or window:<id>")?;
    let n: u32 = n.parse().context("display:<id> or window:<id>")?;
    let c = content()?;
    let ended: Arc<Mutex<Option<String>>> = Arc::default();
    let eye = Eye::new(on, sound.clone(), ended.clone());
    autoreleasepool(|_| {
        // SAFETY: documented API of ScreenCaptureKit; what is made here is kept by the stream or released.
        unsafe {
            let array: Obj = msg_send![objc2::class!(NSArray), array];
            let alloc: Obj = msg_send![kit(c"SCContentFilter")?, alloc];
            let (filter, size): (Option<Retained<AnyObject>>, (u32, u32)) = match kind {
                "display" => {
                    let all: Obj = msg_send![&*c, displays];
                    let d = items(all).into_iter().find(|d| { let x: u32 = msg_send![*d, displayID]; x == n }).context("that display is not there")?;
                    let f: Obj = msg_send![alloc, initWithDisplay: d, excludingWindows: array];
                    (Retained::from_raw(f), (CGDisplayPixelsWide(n) as u32, CGDisplayPixelsHigh(n) as u32))
                }
                "window" => {
                    let all: Obj = msg_send![&*c, windows];
                    let w = items(all).into_iter().find(|w| { let x: u32 = msg_send![*w, windowID]; x == n }).context("that window is not there")?;
                    let r: objc2_core_foundation::CGRect = msg_send![w, frame];
                    let f: Obj = msg_send![alloc, initWithDesktopIndependentWindow: w];
                    (Retained::from_raw(f), (r.size.width as u32, r.size.height as u32))
                }
                _ => bail!("display:<id> or window:<id>"),
            };
            let filter = filter.context("the screen cannot be recorded")?;
            let scale: f32 = if { let r: bool = msg_send![&*filter, respondsToSelector: objc2::sel!(pointPixelScale)]; r } { msg_send![&*filter, pointPixelScale] } else { 1.0 };
            // (even, as 4:2:0 needs it)
            let even = |x: u32| (((x as f32 * scale.max(1.0)) as u32).clamp(64, 8192)) & !1;
            let size = (even(size.0), even(size.1));
            let cfg: Obj = msg_send![kit(c"SCStreamConfiguration")?, new];
            let cfg = Retained::from_raw(cfg).context("the screen cannot be recorded")?;
            let () = msg_send![&*cfg, setWidth: size.0 as usize];
            let () = msg_send![&*cfg, setHeight: size.1 as usize];
            let () = msg_send![&*cfg, setMinimumFrameInterval: CMTime::new(1000, (rate * 1000.0).round() as i32)];
            let () = msg_send![&*cfg, setPixelFormat: pn_gpu::fourcc(b"420v")];
            // what the movie says it is (Rec.709), whatever the display has
            let () = msg_send![&*cfg, setColorMatrix: kCGDisplayStreamYCbCrMatrix_ITU_R_709_2];
            let () = msg_send![&*cfg, setColorSpaceName: kCGColorSpaceITUR_709];
            let () = msg_send![&*cfg, setQueueDepth: 8isize];
            let () = msg_send![&*cfg, setShowsCursor: Bool::YES];
            if sound.is_some() {
                let () = msg_send![&*cfg, setCapturesAudio: Bool::YES];
                let () = msg_send![&*cfg, setSampleRate: 48000isize];
                let () = msg_send![&*cfg, setChannelCount: 2isize];
            }
            let alloc: Obj = msg_send![kit(c"SCStream")?, alloc];
            let s: Obj = msg_send![alloc, initWithFilter: &*filter, configuration: &*cfg, delegate: &*eye];
            let s = Retained::from_raw(s).context("the screen cannot be recorded")?;
            for kind in if sound.is_some() { &[0isize, 1][..] } else { &[0][..] } {
                let mut e: Obj = std::ptr::null_mut();
                let ok: Bool = msg_send![&*s, addStreamOutput: &*eye, type: *kind, sampleHandlerQueue: queue(), error: &mut e];
                ensure!(ok.as_bool(), "the screen cannot be recorded: {}", error(e));
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let began = RcBlock::new(move |e: Obj| _ = tx.send(if e.is_null() { Ok(()) } else { Err(error(e)) }));
            let () = msg_send![&*s, startCaptureWithCompletionHandler: &*began];
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => bail!("the screen cannot be recorded: {e}"),
                Err(_) => bail!("the screen cannot be recorded: macOS does not answer"),
            }
            Ok(Stream { of: Sendable(s), eye: eye.clone(), camera: false, ended: ended.clone(), size })
        }
    })
}
/// A camera, as it is set.
pub fn camera(id: &str, on: OnPicture) -> Result<Stream> {
    camera_as(id, on, None)
}
/// A camera or a capture stick with a size and a rate of its own (`Seen::formats`).
pub fn camera_as(id: &str, on: OnPicture, set: Option<(u32, u32, f64)>) -> Result<Stream> {
    ensure!(camera_permission() == Permission::Granted, "Pounce may not use cameras: System Settings › Privacy & Security › Camera");
    let uid = id.strip_prefix("camera:").unwrap_or(id);
    let ended: Arc<Mutex<Option<String>>> = Arc::default();
    let eye = Eye::new(on, None, ended.clone());
    autoreleasepool(|_| {
        // SAFETY: documented API of AVFoundation; what is made here is kept by the session or released.
        unsafe {
            let want = CFString::from_str(uid);
            let want: &AnyObject = want.as_ref();
            let d: Obj = msg_send![av(c"AVCaptureDevice")?, deviceWithUniqueID: want];
            ensure!(!d.is_null(), "that camera is not there");
            let mut e: Obj = std::ptr::null_mut();
            let input: Obj = msg_send![av(c"AVCaptureDeviceInput")?, deviceInputWithDevice: d, error: &mut e];
            ensure!(!input.is_null(), "the camera cannot be opened: {}", error(e));
            let s: Obj = msg_send![av(c"AVCaptureSession")?, new];
            let s = Retained::from_raw(s).context("the camera cannot be opened")?;
            let out: Obj = msg_send![av(c"AVCaptureVideoDataOutput")?, new];
            let out = Retained::from_raw(out).context("the camera cannot be opened")?;
            // kCVPixelBufferPixelFormatTypeKey is "PixelFormatType"
            let key = CFString::from_static_str("PixelFormatType");
            let key: &AnyObject = key.as_ref();
            let fmt: Obj = msg_send![objc2::class!(NSNumber), numberWithUnsignedInt: pn_gpu::fourcc(b"420v")];
            let settings: Obj = msg_send![objc2::class!(NSDictionary), dictionaryWithObject: fmt, forKey: key];
            let () = msg_send![&*out, setVideoSettings: settings];
            let () = msg_send![&*out, setAlwaysDiscardsLateVideoFrames: Bool::YES];
            let () = msg_send![&*out, setSampleBufferDelegate: &*eye, queue: queue()];
            let (a, b): (Bool, Bool) = (msg_send![&*s, canAddInput: input], msg_send![&*s, canAddOutput: &*out]);
            ensure!(a.as_bool() && b.as_bool(), "the camera cannot be opened: another program has it");
            let () = msg_send![&*s, beginConfiguration];
            let () = msg_send![&*s, addInput: input];
            let () = msg_send![&*s, addOutput: &*out];
            if let Some((w, h, fps)) = set {
                let all: Obj = msg_send![d, formats];
                let fits = |f: Obj| {
                    let fd: *const c_void = msg_send![f, formatDescription];
                    let dim = if fd.is_null() { Dim(0, 0) } else { CMVideoFormatDescriptionGetDimensions(fd) };
                    let ranges: Obj = msg_send![f, videoSupportedFrameRateRanges];
                    (dim.0 as u32 & !1, dim.1 as u32 & !1) == (w, h)
                        && items(ranges).into_iter().any(|r| { let (lo, hi): (f64, f64) = (msg_send![r, minFrameRate], msg_send![r, maxFrameRate]); fps >= lo - 0.01 && fps <= hi + 0.01 })
                };
                let f = items(all).into_iter().find(|f| fits(*f));
                let f = f.with_context(|| format!("the device gives no {w} x {h} at {fps:.3} pictures a second"));
                let mut e: Obj = std::ptr::null_mut();
                let locked = f.is_ok() && { let ok: Bool = msg_send![d, lockForConfiguration: &mut e]; ok.as_bool() };
                if let (Ok(f), true) = (&f, locked) {
                    let () = msg_send![d, setActiveFormat: *f];
                    // (a rate of television is 1001 parts of the whole: SMPTE ST 12-1)
                    let t = if (fps * 1001.0 / 1000.0 - (fps * 1001.0 / 1000.0).round()).abs() < 0.01 && fps.fract() > 0.5 { CMTime::new(1001, (fps * 1001.0 / 1000.0).round() as i32 * 1000) } else { CMTime::new(1000, (fps * 1000.0).round() as i32) };
                    let () = msg_send![d, setActiveVideoMinFrameDuration: t];
                    let () = msg_send![d, setActiveVideoMaxFrameDuration: t];
                    let () = msg_send![d, unlockForConfiguration];
                }
                let () = msg_send![&*s, commitConfiguration];
                f?;
                ensure!(locked, "the device cannot be set: {}", error(e));
            } else {
                let () = msg_send![&*s, commitConfiguration];
            }
            let clock: *mut c_void = msg_send![&*s, synchronizationClock];
            eye.ivars().clock.store(clock, Ordering::Release);
            let () = msg_send![&*s, startRunning];
            let f: Obj = msg_send![d, activeFormat];
            let fd: *const c_void = msg_send![f, formatDescription];
            let dim = CMVideoFormatDescriptionGetDimensions(fd);
            Ok(Stream { of: Sendable(s), eye: eye.clone(), camera: true, ended: ended.clone(), size: ((dim.0 as u32) & !1, (dim.1 as u32) & !1) })
        }
    })
}
#[repr(C)]
struct Dim(i32, i32);
unsafe extern "C" {
    fn CMVideoFormatDescriptionGetDimensions(d: *const c_void) -> Dim;
}
const _: fn() = || {
    // (the class is what the messages expect)
    let _ = <Eye as ClassType>::class;
};
#[cfg(test)]
mod tests {
    use super::*;
    /// A test is given neither the screen nor a camera of the person at this Mac, whatever whoever started it was allowed (`screen`, `windows`, `camera_as` and
    /// `ask_for_camera` ask these first: they are not called here, not even to see them refuse).
    #[test]
    fn a_test_has_no_camera_and_no_screen() {
        assert!(!pn_base::person::devices() && !may_see_screen() && cameras().is_empty() && camera_permission() == Permission::NotTheApp);
    }
}
