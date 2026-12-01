//! Apple's classifier of sounds (SoundAnalysis): three hundred kinds, each with how sure it is, in windows of a file. On this Mac, without a permission.
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, class, define_class, extern_protocol, msg_send};
use objc2_foundation::{NSArray, NSError, NSString};
use pn_base::*;
use std::sync::Mutex;

/// Samples that are handed over at a time.
const CHUNK: usize = 1 << 16;

#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {}
#[link(name = "SoundAnalysis", kind = "framework")]
unsafe extern "C" {
    static SNClassifierIdentifierVersion1: Option<&'static NSString>;
}

/// CMTime and CMTimeRange as they lie in memory.
#[repr(C)]
#[derive(Clone, Copy)]
struct MediaTime {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct MediaRange {
    start: MediaTime,
    dur: MediaTime,
}
// SAFETY: the layouts and encodings of CoreMedia's structs.
unsafe impl objc2::Encode for MediaTime {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
}
// SAFETY: as above.
unsafe impl objc2::Encode for MediaRange {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct("?", &[MediaTime::ENCODING, MediaTime::ENCODING]);
}
impl MediaTime {
    fn secs(self) -> f64 {
        if self.scale > 0 { self.value as f64 / self.scale as f64 } else { 0.0 }
    }
}
/// One window: from, to in seconds, and every kind with how sure it is, the surest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub from: f64,
    pub to: f64,
    pub kinds: Vec<(String, f32)>,
}
extern_protocol!(
    /// Who is told what is heard.
    unsafe trait SNResultsObserving: NSObjectProtocol {}
);
#[derive(Default)]
struct Told {
    heard: Mutex<Vec<Heard>>,
    error: Mutex<Option<String>>,
}
define_class!(
    // SAFETY: a plain NSObject subclass whose state is behind locks.
    #[unsafe(super(NSObject))]
    #[ivars = Told]
    struct Observer;
    // SAFETY: nothing is asked of the protocol.
    unsafe impl NSObjectProtocol for Observer {}
    // SAFETY: the three methods of the protocol, with its signatures.
    unsafe impl SNResultsObserving for Observer {
        #[unsafe(method(request:didProduceResult:))]
        fn result(&self, _request: &AnyObject, r: &AnyObject) {
            // SAFETY: results of a classification request are SNClassificationResult.
            unsafe {
                let range: MediaRange = msg_send![r, timeRange];
                let all: Retained<NSArray<AnyObject>> = msg_send![r, classifications];
                let kinds = all.iter().map(|c| {
                    let id: Retained<NSString> = msg_send![&*c, identifier];
                    let sure: f64 = msg_send![&*c, confidence];
                    (id.to_string(), sure as f32)
                });
                let kinds = kinds.collect();
                if let Ok(mut v) = self.ivars().heard.lock() {
                    v.push(Heard { from: range.start.secs(), to: range.start.secs() + range.dur.secs(), kinds })
                }
            }
        }
        #[unsafe(method(request:didFailWithError:))]
        fn failed(&self, _request: &AnyObject, e: &NSError) {
            if let Ok(mut x) = self.ivars().error.lock() {
                *x = Some(e.localizedDescription().to_string())
            }
        }
        #[unsafe(method(requestDidComplete:))]
        fn done(&self, _request: &AnyObject) {}
    }
);
impl Observer {
    fn new() -> Retained<Observer> {
        let this = Observer::alloc().set_ivars(Told::default());
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}
/// Classifies mono sound in windows of `window` seconds (half a second at least), so much of each (0 to 0.99) over the one before.
pub fn classify(x: &[f32], rate: u32, window: f64, overlap: f64) -> Result<Vec<Heard>> {
    pn_gpu::autorelease(|| {
        let obs = Observer::new();
        // SAFETY: documented initialisers and methods of SoundAnalysis and AVFAudio with the argument types they have; what they return is checked for nil, and
        // the samples are written into the buffer's own memory, which has room for as many as it was made for.
        unsafe {
            let name = SNClassifierIdentifierVersion1.context("this Mac has no classifier of sounds")?;
            let req: objc2::rc::Allocated<AnyObject> = msg_send![class!(SNClassifySoundRequest), alloc];
            let req: std::result::Result<Retained<AnyObject>, Retained<NSError>> = msg_send![req, initWithClassifierIdentifier: name, error: _];
            let req = req.map_err(|e| anyhow!("the classifier of sounds: {}", e.localizedDescription()))?;
            let _: () = msg_send![&*req, setOverlapFactor: overlap];
            let t = MediaTime { value: (window * 1000.0) as i64, scale: 1000, flags: 1, epoch: 0 };
            let _: () = msg_send![&*req, setWindowDuration: t];
            let f: objc2::rc::Allocated<AnyObject> = msg_send![class!(AVAudioFormat), alloc];
            let f: Option<Retained<AnyObject>> = msg_send![f, initStandardFormatWithSampleRate: rate as f64, channels: 1u32];
            let f = f.context("the classifier of sounds: no such format")?;
            let an: objc2::rc::Allocated<AnyObject> = msg_send![class!(SNAudioStreamAnalyzer), alloc];
            let an: Option<Retained<AnyObject>> = msg_send![an, initWithFormat: &*f];
            let an = an.context("the classifier of sounds does not begin")?;
            let o: &ProtocolObject<dyn SNResultsObserving> = ProtocolObject::from_ref(&*obs);
            let r: std::result::Result<(), Retained<NSError>> = msg_send![&*an, addRequest: &*req, withObserver: o, error: _];
            r.map_err(|e| anyhow!("the classifier of sounds: {}", e.localizedDescription()))?;
            for (k, c) in x.chunks(CHUNK).enumerate() {
                let b: objc2::rc::Allocated<AnyObject> = msg_send![class!(AVAudioPCMBuffer), alloc];
                let b: Option<Retained<AnyObject>> = msg_send![b, initWithPCMFormat: &*f, frameCapacity: CHUNK as u32];
                let b = b.context("the classifier of sounds: no buffer")?;
                let _: () = msg_send![&*b, setFrameLength: c.len() as u32];
                let to: *const *mut f32 = msg_send![&*b, floatChannelData];
                ensure!(!to.is_null() && !(*to).is_null(), "the classifier of sounds: no buffer");
                std::ptr::copy_nonoverlapping(c.as_ptr(), *to, c.len());
                let _: () = msg_send![&*an, analyzeAudioBuffer: &*b, atAudioFramePosition: (k * CHUNK) as i64];
            }
            // (returns when everything was heard, and told)
            let _: () = msg_send![&*an, completeAnalysis];
        }
        let e = obs.ivars().error.lock().ok().and_then(|mut e| e.take());
        ensure!(e.is_none(), "the classifier of sounds: {}", e.unwrap_or_default());
        let v = obs.ivars().heard.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
        Ok(v)
    })
}
