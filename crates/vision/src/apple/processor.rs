//! Frame processors of VideoToolbox (macOS 15.4 and later): pictures between two, a larger picture. What this Mac has is asked when it is wanted (`why_not`);
//! nothing is downloaded: a processor whose model the system does not have yet is told as one that is not there.
//!
//! **No processor that opens a client of the hardware encoder stands here**, whatever it makes: several processes at that at once took this Mac down (docs/WORKING.md,
//! rule 1), and nobody who looks at a picture holds the encoder's turn. `VTTemporalNoiseFilter` does, all the while it works, and is not used; the two here do with a
//! motion of their own, so they are given one or none.
//!
//! Sessions live on one thread of their own (they are not made for several), every call waits for its picture, and one that does not come within `PATIENCE` is given
//! up together with the thread: the caller falls back to what Pounce does itself. The work goes into a command of ours, so that it is known when it is done: the call
//! of the processor's own returns when it has handed its work over, and on a Mac with nothing else to do a picture was read before it was there (a frame of nothing
//! but broken numbers, twice in three runs). Whatever it gives is looked at before it is used (`once`), and one that is not whole is asked for once more. Every call is told as unrelated to the one before ("random"), so that a picture
//! depends on its own frames and on nothing that was asked earlier.
use super::*;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use objc2::runtime::{AnyClass, ProtocolObject};
use objc2_core_media::CMTime;
use objc2_core_foundation::CFDictionary;
use objc2_core_video::CVPixelBufferCreate;
use objc2_video_toolbox::*;
use parking_lot::Mutex;
use pn_gpu::{Cmd, ComputePso, NewPixelBuffer, fmt, fourcc, fourcc_str, gpu};
use std::time::Duration;

/// A picture is enlarged by this.
pub const ENLARGES: u32 = 4;
/// A picture that does not come within this is not waited for.
const PATIENCE: Duration = Duration::from_secs(20);

/// What is asked of a processor.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Processor {
    /// Pictures between two ('RGhA').
    Between,
    /// Four times as many pixels along each side, by the model of the system ('RGhA').
    Enlarge,
}
enum Ask {
    Between(Box<Pair>, Vec<f32>),
    Enlarge(PixelBuffer),
}
/// Two pictures ('RGhA') and how what they show moves from one to the other and back ('2C0h' of `flow_size`, in its own pixels).
#[derive(Clone)]
pub struct Pair {
    pub a: PixelBuffer,
    pub b: PixelBuffer,
    pub there: PixelBuffer,
    pub back: PixelBuffer,
}
type Asked = (Ask, Sender<Result<Vec<PixelBuffer>>>);

/// The thread that has the sessions. None: one that did not answer; whoever asks next makes another.
static WORKER: Mutex<Option<Sender<Asked>>> = Mutex::new(None);
/// How many threads were given up: more than two are not.
static LOST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn ask(a: Ask) -> Result<Vec<PixelBuffer>> {
    use std::sync::atomic::Ordering::Relaxed;
    ensure!(LOST.load(Relaxed) < 2, "the frame processors of the system do not answer");
    let (tx, rx) = bounded(1);
    let to = {
        let mut g = WORKER.lock();
        g.get_or_insert_with(|| {
            let (s, r): (Sender<Asked>, Receiver<Asked>) = bounded(16);
            pn_base::sys::spawn("pounce.processor", pn_base::sys::Qos::UserInitiated, move || {
                let mut all = Sessions::default();
                for (a, back) in r {
                    let _ = back.send(autorelease(|| all.run(a)));
                }
            });
            s
        })
        .clone()
    };
    if to.send((a, tx)).is_err() {
        *WORKER.lock() = None;
        bail!("the frame processors of the system ended")
    }
    match rx.recv_timeout(PATIENCE) {
        Ok(r) => r,
        Err(e) => {
            *WORKER.lock() = None;
            LOST.fetch_add(1, Relaxed);
            match e {
                RecvTimeoutError::Timeout => bail!("the frame processor of the system did not answer within {} s", PATIENCE.as_secs()),
                RecvTimeoutError::Disconnected => bail!("the frame processors of the system ended"),
            }
        }
    }
}
/// Pictures between two, one for every phase (0 to 1). The motion is handed to the processor: what it would find itself it finds with the encoder of the Mac
/// (measured: a client of AppleAVE2 comes with it and none with a motion that is given), which is somebody else's while a film is written.
pub fn between(p: &Pair, phases: &[f32]) -> Result<Vec<PixelBuffer>> {
    let same = |x: &PixelBuffer, y: &PixelBuffer| x.width() == y.width() && x.height() == y.height();
    ensure!(same(&p.a, &p.b) && same(&p.there, &p.back) && !phases.is_empty(), "two pictures of one size");
    ask(Ask::Between(Box::new(p.clone()), phases.to_vec()))
}
/// The size of the motion that the processor takes for pictures of `w` x `h`.
pub fn flow_size(w: u32, h: u32) -> Result<(u32, u32)> {
    ensure!(AnyClass::get(c"VTOpticalFlowConfiguration").is_some(), "{NOT_HERE}");
    autorelease(|| {
        // SAFETY: the class is there; an initializer that refuses the size returns nil.
        let c = unsafe {
            VTOpticalFlowConfiguration::initWithFrameWidth_frameHeight_qualityPrioritization_revision(
                VTOpticalFlowConfiguration::alloc(),
                w as isize,
                h as isize,
                VTOpticalFlowConfigurationQualityPrioritization::Normal,
                VTOpticalFlowConfiguration::defaultRevision(),
            )
        }
        .with_context(|| format!("the frame processor takes no pictures of {w} x {h}"))?;
        // SAFETY: plain getter.
        let a = unsafe { c.destinationPixelBufferAttributes() };
        let of = |k: &str| a.objectForKey(&NSString::from_str(k)).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.as_u32());
        of("Width").zip(of("Height")).filter(|s| s.0 > 0 && s.1 > 0).context("the frame processor does not say how it takes motion")
    })
}
/// A picture ('RGhA') of four times as many pixels along each side.
pub fn enlarge(p: &PixelBuffer) -> Result<PixelBuffer> {
    ask(Ask::Enlarge(p.clone()))?.pop().context("no picture")
}
/// Why a processor is not there for pictures of this size. None: it is.
pub fn why_not(p: Processor, w: u32, h: u32) -> Option<String> {
    autorelease(|| configuration(p, w, h).err().map(|e| format!("{e:#}")))
}
/// What its pictures depend on: the version of the system and of the algorithm (part of the key of what is kept).
pub fn version(p: Processor) -> String {
    static OS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let os = OS.get_or_init(|| pn_base::sys::about(c"kern.osversion"));
    let of = match p {
        Processor::Between => revision(c"VTFrameRateConversionConfiguration", || unsafe { VTFrameRateConversionConfiguration::defaultRevision().0 as i64 }),
        Processor::Enlarge => revision(c"VTSuperResolutionScalerConfiguration", || unsafe { VTSuperResolutionScalerConfiguration::defaultRevision().0 as i64 }),
    };
    format!("{os}/{of}")
}
fn revision(class: &std::ffi::CStr, f: impl FnOnce() -> i64) -> i64 {
    // (asking a class that is not there would end the program)
    if AnyClass::get(class).is_some() { f() } else { 0 }
}
const NOT_HERE: &str = "this macOS has no such frame processor";

enum Configuration {
    Between(Retained<VTFrameRateConversionConfiguration>),
    Enlarge(Retained<VTSuperResolutionScalerConfiguration>),
}
impl Configuration {
    fn as_dyn(&self) -> &ProtocolObject<dyn VTFrameProcessorConfiguration> {
        match self {
            Configuration::Between(c) => ProtocolObject::from_ref(&**c),
            Configuration::Enlarge(c) => ProtocolObject::from_ref(&**c),
        }
    }
    fn attributes(&self, out: bool) -> Retained<NSDictionary<NSString, objc2::runtime::AnyObject>> {
        // SAFETY: plain getters of a live configuration.
        unsafe {
            match (self, out) {
                (Configuration::Between(c), false) => c.sourcePixelBufferAttributes(),
                (Configuration::Between(c), true) => c.destinationPixelBufferAttributes(),
                (Configuration::Enlarge(c), false) => c.sourcePixelBufferAttributes(),
                (Configuration::Enlarge(c), true) => c.destinationPixelBufferAttributes(),
            }
        }
    }
}
fn configuration(p: Processor, w: u32, h: u32) -> Result<Configuration> {
    let (iw, ih) = (w as isize, h as isize);
    if REFUSED.load(std::sync::atomic::Ordering::Relaxed) {
        bail!("{NOT_HERE}")
    }
    // SAFETY (both): the class is there, its own class methods say that it is supported here, and the sizes are within what it says; an initializer that
    // refuses them returns nil, which is told.
    match p {
        Processor::Between => {
            ensure!(AnyClass::get(c"VTFrameRateConversionConfiguration").is_some(), "{NOT_HERE}");
            unsafe {
                ensure!(VTFrameRateConversionConfiguration::isSupported(), "{NOT_HERE}");
                ensure!(w <= 8192 && h <= 4320, "pictures of {w} x {h} are too large for the frame processor (8192 x 4320)");
                let c = VTFrameRateConversionConfiguration::initWithFrameWidth_frameHeight_usePrecomputedFlow_qualityPrioritization_revision(
                    VTFrameRateConversionConfiguration::alloc(),
                    iw,
                    ih,
                    true,
                    VTFrameRateConversionConfigurationQualityPrioritization::Quality,
                    VTFrameRateConversionConfiguration::defaultRevision(),
                );
                Ok(Configuration::Between(c.with_context(|| format!("the frame processor takes no pictures of {w} x {h}"))?))
            }
        }
        Processor::Enlarge => {
            ensure!(AnyClass::get(c"VTSuperResolutionScalerConfiguration").is_some(), "{NOT_HERE}");
            unsafe {
                ensure!(VTSuperResolutionScalerConfiguration::isSupported(), "{NOT_HERE}");
                ensure!(w <= 1920 && h <= 1080, "pictures of {w} x {h} are too large for the frame processor (1920 x 1080)");
                let c = VTSuperResolutionScalerConfiguration::initWithFrameWidth_frameHeight_scaleFactor_inputType_usePrecomputedFlow_qualityPrioritization_revision(
                    VTSuperResolutionScalerConfiguration::alloc(),
                    iw,
                    ih,
                    ENLARGES as isize,
                    VTSuperResolutionScalerConfigurationInputType::Video,
                    // (a picture alone has no motion)
                    true,
                    VTSuperResolutionScalerConfigurationQualityPrioritization::Normal,
                    VTSuperResolutionScalerConfiguration::defaultRevision(),
                )
                .with_context(|| format!("the frame processor takes no pictures of {w} x {h}"))?;
                // (never fetched by us)
                ensure!(c.configurationModelStatus() == VTSuperResolutionScalerConfigurationModelStatus::Ready, "the model of the frame processor is not on this Mac");
                Ok(Configuration::Enlarge(c))
            }
        }
    }
}
static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// For tests: as on a macOS that has none of them.
#[doc(hidden)]
pub fn refuse(on: bool) {
    REFUSED.store(on, std::sync::atomic::Ordering::Relaxed)
}

/// One session a processor and size, the last two.
#[derive(Default)]
struct Sessions {
    v: Vec<Session>,
    count: i64,
}
struct Session {
    of: (Processor, u32, u32),
    cfg: Configuration,
    run: Retained<VTFrameProcessor>,
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: a session that was started; nothing of it is under way (every call waits).
        unsafe { self.run.endSession() }
    }
}
impl Sessions {
    fn run(&mut self, a: Ask) -> Result<Vec<PixelBuffer>> {
        match a {
            Ask::Between(pair, phases) => {
                let Pair { a: x, b: y, there, back } = &*pair;
                let i = self.session(Processor::Between, x.width(), x.height())?;
                let s = &self.v[i];
                let (t, n) = (self.count, phases.len() as i64 + 1);
                self.count += n + 1;
                let (fx, fy) = (frame(x.cf(), t, 1)?, frame(y.cf(), t + n, 1)?);
                // SAFETY: two buffers of one size, of the format and the size that the processor of the motion itself would write.
                let flow = unsafe { VTFrameProcessorOpticalFlow::initWithForwardFlow_backwardFlow(VTFrameProcessorOpticalFlow::alloc(), there.cf(), back.cf()) }.context("the frame processor refuses this motion")?;
                let outs = phases.iter().map(|_| buffer(&s.cfg, true, x.width(), x.height())).collect::<Result<Vec<_>>>()?;
                let frames = outs.iter().enumerate().map(|(k, p)| frame(p, t + 1 + k as i64, 1)).collect::<Result<Vec<_>>>()?;
                let numbers: Vec<_> = phases.iter().map(|p| NSNumber::new_f32(p.clamp(0.0, 1.0))).collect();
                // SAFETY: frames of one size and format, as many phases as outputs; all of them live until the call has returned.
                let p = unsafe {
                    VTFrameRateConversionParameters::initWithSourceFrame_nextFrame_opticalFlow_interpolationPhase_submissionMode_destinationFrames(
                        VTFrameRateConversionParameters::alloc(),
                        &fx,
                        &fy,
                        Some(&flow),
                        &NSArray::from_retained_slice(&numbers),
                        VTFrameRateConversionParametersSubmissionMode::Random,
                        &NSArray::from_retained_slice(&frames),
                    )
                }
                .context("the frame processor refuses these pictures")?;
                process(s, ProtocolObject::from_ref(&*p), &outs)
            }
            Ask::Enlarge(x) => {
                let i = self.session(Processor::Enlarge, x.width(), x.height())?;
                let s = &self.v[i];
                self.count += 2;
                let fx = frame(x.cf(), self.count, 1)?;
                let out = buffer(&s.cfg, true, x.width() * 4, x.height() * 4)?;
                let fo = frame(&out, self.count, 1)?;
                // SAFETY: as above; no frame before it.
                let p = unsafe {
                    VTSuperResolutionScalerParameters::initWithSourceFrame_previousFrame_previousOutputFrame_opticalFlow_submissionMode_destinationFrame(
                        VTSuperResolutionScalerParameters::alloc(),
                        &fx,
                        None,
                        None,
                        None,
                        VTSuperResolutionScalerParametersSubmissionMode::Random,
                        &fo,
                    )
                }
                .context("the frame processor refuses this picture")?;
                process(s, ProtocolObject::from_ref(&*p), &[out])
            }
        }
    }
    /// Its place in the list.
    fn session(&mut self, p: Processor, w: u32, h: u32) -> Result<usize> {
        if let Some(i) = self.v.iter().position(|s| s.of == (p, w, h)) {
            return Ok(i);
        }
        let cfg = configuration(p, w, h)?;
        // (two at a time: each has the memory of its size)
        if self.v.len() >= 2 {
            self.v.remove(0);
        }
        // SAFETY: plain initializer; the configuration is one that its class made for this size.
        let run = unsafe { VTFrameProcessor::new() };
        unsafe { run.startSessionWithConfiguration_error(cfg.as_dyn()) }.or_else(|e| failed("frame processor", e))?;
        self.v.push(Session { of: (p, w, h), cfg, run });
        Ok(self.v.len() - 1)
    }
}
/// The pictures that the parameters name (`outs`), when they are there and whole.
fn process(s: &Session, p: &ProtocolObject<dyn VTFrameProcessorParameters>, outs: &[CFRetained<CVPixelBuffer>]) -> Result<Vec<PixelBuffer>> {
    let _p = perf::scope("vision.processor");
    let mut r = once(s, p, outs);
    if let Err(e) = &r {
        logw!("processor", "{e:#}: asked once more");
        r = once(s, p, outs)
    }
    r
}
/// In one command: the pictures are made into none, so that what the processor does not write is seen; it writes them; a colour that is no number is counted. They
/// are opaque then, as what was given to it: the one that enlarges writes that as a whole number (65535), which is none of these halves.
fn once(s: &Session, p: &ProtocolObject<dyn VTFrameProcessorParameters>, outs: &[CFRetained<CVPixelBuffer>]) -> Result<Vec<PixelBuffer>> {
    let pso = |name: &str| gpu().compute_pipeline(&gpu().compile("vision.processor", include_str!("../shaders/processor.metal"))?, name, &[]);
    let (none, whole) = (pso("pr_none")?, pso("pr_whole")?);
    // SAFETY: buffers that were made here; nobody else has them before they are returned.
    let pics: Vec<NewPixelBuffer> = outs.iter().map(|o| unsafe { NewPixelBuffer::from_cf(o.clone()) }).collect();
    let tex = pics.iter().map(|b| b.texture(0, fmt::RGBA16F)).collect::<Result<Vec<_>>>()?;
    let bad = gpu().main.buffer(4);
    bad.write(0, &[0u32]);
    let mut cmd = gpu().main.cmd("frame processor");
    let mut each = |cmd: &mut Cmd, k: &ComputePso| {
        for t in &tex {
            cmd.compute("frame processor", |e| {
                e.pipeline(k);
                e.tex(0, t);
                e.buf(0, &bad);
                e.dispatch(t.width() as usize, t.height() as usize)
            })
        }
    };
    each(&mut cmd, &none);
    // SAFETY: parameters of the class that belongs to the configuration of the session; everything they name lives until the command has been waited for.
    cmd.by_others(|cb| unsafe { s.run.processWithCommandBuffer_parameters(cb, p) });
    each(&mut cmd, &whole);
    cmd.commit().wait()?;
    let n = bad.read::<u32>(0, 1)[0];
    ensure!(n == 0 && !pn_base::fault::take("processor.broken"), "the frame processor of the system gave a picture that is not whole ({n} pixels of it)");
    drop(tex);
    Ok(pics.into_iter().map(NewPixelBuffer::freeze).collect())
}
fn frame(b: &CVPixelBuffer, t: i64, rate: i32) -> Result<Retained<VTFrameProcessorFrame>> {
    // SAFETY: an IOSurface buffer of a format that the configuration names.
    unsafe { VTFrameProcessorFrame::initWithBuffer_presentationTimeStamp(VTFrameProcessorFrame::alloc(), b, CMTime::new(t, rate)) }.context("the frame processor takes no such buffer")
}
/// A buffer as the configuration wants it.
fn buffer(c: &Configuration, out: bool, w: u32, h: u32) -> Result<CFRetained<CVPixelBuffer>> {
    let (a, format) = (c.attributes(out), fourcc(b"RGhA"));
    // SAFETY: a dictionary of Foundation is one of Core Foundation.
    let a: &CFDictionary = unsafe { &*(Retained::as_ptr(&a) as *const CFDictionary) };
    let mut p: *mut CVPixelBuffer = std::ptr::null_mut();
    // SAFETY: valid out pointer and dictionary; create rule.
    let r = unsafe { CVPixelBufferCreate(None, w as usize, h as usize, format, Some(a), NonNull::from(&mut p)) };
    ensure!(r == 0, "no pixel buffer of {w} x {h} '{}' ({r})", fourcc_str(format));
    Ok(unsafe { CFRetained::from_raw(NonNull::new(p).context("null pixel buffer")?) })
}
