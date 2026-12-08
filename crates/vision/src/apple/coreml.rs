//! Core ML models that make a picture of a picture (`crate::style`). The classes are found by name when one is asked for; a model is compiled by the system once, into a folder of
//! Pounce's own, and runs on the processor and the GPU.
use super::*;
use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSURL;
use pn_gpu::fourcc;
use std::path::Path;

/// One that is ready. Core ML takes one prediction of it at a time: its owner holds a lock.
pub(crate) struct Model {
    it: Retained<AnyObject>,
    input: Retained<NSString>,
    output: Retained<NSString>,
    pub width: u32,
    pub height: u32,
}
// SAFETY: a model may be used from any thread, by one at a time (MLModel, "Use an MLModel instance on one thread or one dispatch queue at a time"); `predict` takes it mutably.
unsafe impl Send for Model {}
const NOT_HERE: &str = "Core ML is not on this Mac";
fn class(n: &'static std::ffi::CStr) -> Result<&'static AnyClass> {
    AnyClass::get(n).context(NOT_HERE)
}
fn why(e: Retained<NSError>) -> AnyError {
    anyhow!("{}", e.localizedDescription())
}
type Made<T> = std::result::Result<Retained<T>, Retained<NSError>>;
impl Model {
    /// The model of a file (.mlmodel), compiled as `compiled` (a folder that Pounce keeps; made when it is not there). `input`, `output`: its pictures, as the file calls them.
    pub fn open(file: &Path, compiled: &Path, input: &str, output: &str, (width, height): (u32, u32)) -> Result<Model> {
        autorelease(|| {
            let model = class(c"MLModel")?;
            let url = |p: &Path| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
            if !compiled.exists() {
                // SAFETY: a class method that takes a URL and an error, and answers with a URL.
                let at: Made<NSURL> = unsafe { msg_send![model, compileModelAtURL: &*url(file), error: _] };
                let at = at.map_err(why).context("Core ML does not take the model")?.path().context("Core ML does not take the model")?.to_string();
                if let Some(d) = compiled.parent() {
                    std::fs::create_dir_all(d)?
                }
                // (somebody else may have been quicker)
                if let Err(e) = std::fs::rename(&at, compiled) {
                    ensure!(compiled.exists(), "the model cannot be kept: {e}")
                }
            }
            // SAFETY: a plain object; its property is a number (1: processor and GPU).
            let how: Retained<AnyObject> = unsafe { msg_send![class(c"MLModelConfiguration")?, new] };
            unsafe {
                let _: () = msg_send![&*how, setComputeUnits: 1isize];
            }
            // SAFETY: a class method that takes a URL, a configuration and an error, and answers with a model.
            let it: Made<AnyObject> = unsafe { msg_send![model, modelWithContentsOfURL: &*url(compiled), configuration: &*how, error: _] };
            let it = it.map_err(why).context("Core ML does not take the model")?;
            Ok(Model { it, input: NSString::from_str(input), output: NSString::from_str(output), width, height })
        })
    }
    /// What it makes of a picture of its size: rows of blue, green, red, alpha, from above.
    pub fn predict(&mut self, bgra: &[u8]) -> Result<Vec<u8>> {
        let (w, h) = (self.width as usize, self.height as usize);
        ensure!(bgra.len() == w * h * 4, "a picture of {} bytes is none of {w} x {h}", bgra.len());
        let mut b = PixelBuffer::new(self.width, self.height, fourcc(b"BGRA"))?;
        b.map_write(0, |d, row| d.chunks_mut(row).zip(bgra.chunks(w * 4)).for_each(|(a, b)| a[..w * 4].copy_from_slice(b)))?;
        let b = b.freeze();
        autorelease(|| {
            // SAFETY: the pixel buffer lives; the value keeps it.
            let v: Retained<AnyObject> = unsafe { msg_send![class(c"MLFeatureValue")?, featureValueWithPixelBuffer: b.cf()] };
            let d: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_retained_objects(&[&*self.input], &[v]);
            let p = class(c"MLDictionaryFeatureProvider")?;
            // SAFETY: alloc and init of a class that takes a dictionary of names and values, and an error.
            let p: Made<AnyObject> = unsafe {
                let a: Allocated<AnyObject> = msg_send![p, alloc];
                msg_send![a, initWithDictionary: &*d, error: _]
            };
            let p = p.map_err(why)?;
            // SAFETY: the model and what it is given.
            let o: Made<AnyObject> = unsafe { msg_send![&*self.it, predictionFromFeatures: &*p, error: _] };
            let o = o.map_err(why).context("the model fails")?;
            // SAFETY: plain getters of what it answered; nil is allowed.
            let v: Option<Retained<AnyObject>> = unsafe { msg_send![&*o, featureValueForName: &*self.output] };
            let v = v.context("the model gives no picture")?;
            let px: *mut CVPixelBuffer = unsafe { msg_send![&*v, imageBufferValue] };
            let px = NonNull::new(px).context("the model gives no picture")?;
            // SAFETY: a pixel buffer that the value keeps; it is retained here, and nobody writes it any more.
            let px = unsafe { PixelBuffer::from_cf(CFRetained::retain(px)) };
            ensure!((px.width(), px.height()) == (self.width, self.height) && px.format() == fourcc(b"BGRA"), "the model gives a picture of {} x {}", px.width(), px.height());
            px.map_read(0, |d, row| d.chunks(row).take(h).flat_map(|r| r[..w * 4].to_vec()).collect())
        })
    }
}
