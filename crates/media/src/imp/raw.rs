//! Camera RAW photographs (NEF, ARW, DNG, ProRAW, ...) through the system's RAW engine: developed to linear scene light in Rec.2020 without a tone
//! curve or gamut mapping, and encoded in a logarithmic space, so that a photograph enters the grade like log footage does.
use super::cf::url;
use crate::*;
use objc2::ffi::NSInteger;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::{CFRetained, CFString, CFURL, CGRect, CGSize};
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceExtendedLinearITUR_2020};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use pn_model::{Develop, RawSpace};
use std::ffi::{c_int, c_void};
use std::sync::OnceLock;

#[link(name = "CoreImage", kind = "framework")]
unsafe extern "C" {
    static kCIFormatRGBAh: c_int;
    static kCIContextWorkingColorSpace: &'static NSString;
    static kCIContextWorkingFormat: &'static NSString;
    static kCIContextCacheIntermediates: &'static NSString;
}
const KINDS: &[&str] = &["dng", "arw", "cr2", "cr3", "nef", "nrw", "raf", "orf", "rw2", "pef", "srw", "3fr", "iiq", "rwl"];
/// Files whose data are laid out as TIFF: whether they are whole can be told from their directories.
const TIFF: &[&str] = &["dng", "arw", "cr2", "nef", "nrw", "pef", "srw", "3fr", "iiq", "rwl"];
pub fn is_raw(p: &Path) -> bool {
    KINDS.contains(&file_ext(&p.to_string_lossy()).as_str())
}
/// A file opened for development.
pub struct Raw {
    filter: Retained<AnyObject>,
    /// Upright size at full resolution.
    pub w: u32,
    pub h: u32,
    /// As the camera set it.
    pub kelvin: f32,
    pub tint: f32,
    /// Version of the system's engine that is used ("8", "8.dng").
    pub engine: String,
    /// Whether its lens corrections can be left out, or made.
    pub lens: bool,
    /// What it was shot with, as the file says it; asked for when it is needed.
    path: PathBuf,
}
fn get<T: objc2::encode::Encode>(o: &AnyObject, s: Sel) -> T {
    // SAFETY: only called with getters of CIRAWFilter whose type is T (see the callers), on an object of that class.
    unsafe { objc2::runtime::MessageReceiver::send_message(o, s, ()) }
}
fn set<T: objc2::encode::Encode>(o: &AnyObject, s: Sel, v: T) {
    // SAFETY: only called with setters of CIRAWFilter that take T (see the callers), on an object of that class.
    unsafe { objc2::runtime::MessageReceiver::send_message(o, s, (v,)) }
}
fn yes(o: &AnyObject, s: Sel) -> bool {
    get::<Bool>(o, s).as_bool()
}
impl Raw {
    pub fn open(path: &Path) -> Result<Raw> {
        intact(path)?;
        autoreleasepool(|_| {
            let u: CFRetained<CFURL> = url(path)?;
            // SAFETY: CFURL is NSURL; a class method that returns nil for what it cannot read.
            let filter: Option<Retained<AnyObject>> = unsafe { msg_send![class!(CIRAWFilter), filterWithImageURL: &*(CFRetained::as_ptr(&u).as_ptr() as *const AnyObject)] };
            let filter = filter.with_context(|| unsupported(path))?;
            let size: CGSize = get(&filter, sel!(nativeSize));
            let (w, h) = (size.width.round(), size.height.round());
            ensure!(w >= 1.0 && h >= 1.0 && w * h <= (1u64 << 29) as f64, "{}", unsupported(path));
            let (w, h) = (w as u32, h as u32);
            let turned = get::<u32>(&filter, sel!(orientation)) >= 5;
            let (w, h) = if turned { (h, w) } else { (w, h) };
            let engine = pin(&filter);
            let (kelvin, tint) = (get(&filter, sel!(neutralTemperature)), get(&filter, sel!(neutralTint)));
            let lens = yes(&filter, sel!(isLensCorrectionSupported));
            Ok(Raw { filter, w, h, kelvin, tint, engine, lens, path: path.to_path_buf() })
        })
    }
    /// Size of the developed picture.
    pub fn size(&self, d: &Develop) -> (u32, u32) {
        let k = d.reduce.max(1) as u32;
        ((self.w / k).max(1), (self.h / k).max(1))
    }
    fn settings(&self, d: &Develop) {
        let f = &*self.filter;
        let has = |s: Sel| -> bool {
            // SAFETY: NSObject method.
            unsafe { msg_send![f, respondsToSelector: s] }
        };
        set(f, sel!(setBoostAmount:), 0f32);
        // shadows are not pushed to black
        set(f, sel!(setShadowBias:), 0f32);
        set(f, sel!(setGamutMappingEnabled:), Bool::NO);
        set(f, sel!(setLocalToneMapAmount:), 0f32);
        set(f, sel!(setContrastAmount:), 0f32);
        // what the sensor holds above diffuse white is kept
        set(f, sel!(setExtendedDynamicRangeAmount:), 2f32);
        // another sensitivity is so much more light
        let iso = Some(d.iso).filter(|i| *i > 0).and_then(|i| Some((i as f32 / super::image::iso(&self.path)?).log2())).unwrap_or(0.0);
        set(f, sel!(setExposure:), d.exposure as f32 / 100.0 + iso);
        if d.kelvin > 0 {
            set(f, sel!(setNeutralTemperature:), d.kelvin.clamp(2000, 50_000) as f32);
            set(f, sel!(setNeutralTint:), (d.tint as f32 / 10.0).clamp(-150.0, 150.0));
        }
        if has(sel!(setHighlightRecoveryEnabled:)) && yes(f, sel!(isHighlightRecoverySupported)) {
            set(f, sel!(setHighlightRecoveryEnabled:), Bool::new(!d.clip_highlights));
        }
        let amount = |supported: Sel, to: Sel, v: Option<u8>| {
            if let Some(v) = v.filter(|_| yes(f, supported)) {
                set(f, to, v.min(100) as f32 / 100.0);
            }
        };
        amount(sel!(isLuminanceNoiseReductionSupported), sel!(setLuminanceNoiseReductionAmount:), d.noise);
        amount(sel!(isColorNoiseReductionSupported), sel!(setColorNoiseReductionAmount:), d.noise);
        amount(sel!(isSharpnessSupported), sel!(setSharpnessAmount:), d.sharpness);
        if let Some(on) = d.lens.filter(|_| yes(f, sel!(isLensCorrectionSupported))) {
            set(f, sel!(setLensCorrectionEnabled:), Bool::new(on));
        }
        set(f, sel!(setScaleFactor:), 1f32 / d.reduce.max(1) as f32);
    }
    /// Develops into half float RGBA rows of `row` bytes in linear Rec.2020; the size is that of `size`.
    fn develop(&self, d: &Develop, out: &mut [u8], row: usize) -> Result<()> {
        let (w, h) = self.size(d);
        ensure!(row >= w as usize * 8 && out.len() >= row * h as usize, "the buffer is too small");
        autoreleasepool(|_| {
            self.settings(d);
            // SAFETY: getter that returns nil for what cannot be decoded.
            let image: Option<Retained<AnyObject>> = unsafe { msg_send![&self.filter, outputImage] };
            let image = image.context("the RAW data cannot be decoded")?;
            let extent: CGRect = get(&image, sel!(extent));
            let (iw, ih) = (extent.size.width, extent.size.height);
            ensure!(iw.is_finite() && ih.is_finite() && iw >= 1.0 && ih >= 1.0, "the RAW data cannot be decoded");
            // sizes of reductions are rounded by the engine in its own way
            ensure!((iw - w as f64).abs() <= 8.0 && (ih - h as f64).abs() <= 8.0, "the RAW engine made {iw} x {ih} instead of {w} x {h}");
            let bounds = CGRect { origin: extent.origin, size: CGSize { width: w as f64, height: h as f64 } };
            let context = context()?;
            let space = space()?;
            // SAFETY: the buffer holds h rows of `row` bytes (checked above); the call returns when it is written.
            unsafe {
                let _: () = msg_send![
                    &**context,
                    render: &*image,
                    toBitmap: out.as_mut_ptr() as *mut c_void,
                    rowBytes: row as NSInteger,
                    bounds: bounds,
                    format: kCIFormatRGBAh,
                    colorSpace: &*space
                ];
            }
            Ok(())
        })
    }
    /// For the GPU: 16 bits a channel, encoded; linear light in half float.
    pub fn buffer(&self, d: &Develop) -> Result<PixelBuffer> {
        let (w, h) = self.size(d);
        ensure!(w <= 16384 && h <= 16384, "{w}x{h} is larger than the 16384 pixels per side the GPU supports");
        let linear = d.space == RawSpace::Linear;
        let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(if linear { b"RGhA" } else { b"l64r" }))?;
        pb.map_write(0, |b, row| -> Result<()> {
            self.develop(d, b, row)?;
            if let Some(e) = Encoder::of(d) {
                super::image::bands(b, row, |_, part| part.chunks_mut(row).for_each(|r| e.row(&mut r[..w as usize * 8])));
            }
            Ok(())
        })??;
        Ok(pb.freeze())
    }
    pub fn image(&self, d: &Develop) -> Result<Image> {
        let (w, h) = self.size(d);
        let row = w as usize * 8;
        let mut b = vec![0u8; row * h as usize];
        self.develop(d, &mut b, row)?;
        let linear = d.space == RawSpace::Linear;
        if let Some(e) = Encoder::of(d) {
            super::image::bands(&mut b, row, |_, part| part.chunks_mut(row).for_each(|r| e.row(r)));
        }
        let one = |c: [u8; 2]| if linear { half::f16::from_le_bytes(c).to_f32() } else { u16::from_le_bytes(c) as f32 / 65535.0 };
        let px = b.as_chunks::<8>().0.iter().map(|c| std::array::from_fn(|i| one([c[i * 2], c[i * 2 + 1]]))).collect();
        Ok(Image { w, h, px, color_space: d.space_id() })
    }
}
/// Linear Rec.2020 to code values of a logarithmic space: around black through a table of even steps, above through one over the exponent and the
/// first bits of the fraction.
struct Encoder {
    m: [f32; 9],
    low: Vec<f32>,
    high: Vec<f32>,
    /// The light itself.
    linear: bool,
}
/// Even steps from -1/64 to 1/64.
const EVEN: f32 = 1.0 / 64.0;
const STEPS: usize = 1 << 13;
/// The other table begins at 1/64 and ends at 2^10; 2^11 steps an octave.
const FIRST: u32 = (127 - 6) << 23;
const OCTAVES: u32 = 16;
const SHIFT: u32 = 12;
impl Encoder {
    /// None: the pictures are in that space already.
    fn of(d: &Develop) -> Option<Encoder> {
        let s = pn_color::space(&d.space_id());
        (d.space != RawSpace::Linear || s.gamut != pn_color::Gamut::Rec2020).then(|| Encoder::new(&d.space_id(), d.space == RawSpace::Linear))
    }
    fn new(to: &str, linear: bool) -> Encoder {
        let s = pn_color::space(to);
        let n = (OCTAVES << (23 - SHIFT)) + 2;
        let high = (0..n).map(|i| s.tf.encode(f32::from_bits(FIRST + (i << SHIFT)) as f64) as f32).collect();
        let low = (0..STEPS + 2).map(|i| s.tf.encode((i as f64 / STEPS as f64 * 2.0 - 1.0) * EVEN as f64) as f32).collect();
        Encoder { m: pn_color::Gamut::Rec2020.to(s.gamut).0.map(|v| v as f32), low, high, linear }
    }
    fn code(&self, x: f32) -> f32 {
        let lerp = |t: &[f32], i: usize, k: f32| t[i] + (t[i + 1] - t[i]) * k;
        if x < EVEN {
            let at = ((x + EVEN) * (STEPS as f32 / (2.0 * EVEN))).max(0.0);
            return lerp(&self.low, at as usize, at.fract());
        }
        // what is no number is as bright as it gets
        let b = x.to_bits().wrapping_sub(FIRST);
        if b >= OCTAVES << 23 {
            return 1.0;
        }
        lerp(&self.high, (b >> SHIFT) as usize, (b & ((1 << SHIFT) - 1)) as f32 / (1 << SHIFT) as f32)
    }
    /// Half float pixels become 16-bit ones in place.
    fn row(&self, r: &mut [u8]) {
        let m = &self.m;
        for p in r.as_chunks_mut::<8>().0 {
            let f = |i: usize| half::f16::from_le_bytes([p[i], p[i + 1]]).to_f32();
            let (x, y, z) = (f(0), f(2), f(4));
            let out = [m[0] * x + m[1] * y + m[2] * z, m[3] * x + m[4] * y + m[5] * z, m[6] * x + m[7] * y + m[8] * z];
            if self.linear {
                (0..3).for_each(|i| p[i * 2..i * 2 + 2].copy_from_slice(&half::f16::from_f32(out[i]).to_le_bytes()));
                continue;
            }
            for (i, v) in out.into_iter().enumerate() {
                let c = (self.code(v).clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                p[i * 2..i * 2 + 2].copy_from_slice(&c.to_le_bytes());
            }
            p[6..8].copy_from_slice(&u16::MAX.to_le_bytes());
        }
    }
}
fn unsupported(path: &Path) -> String {
    format!("{}: this version of macOS cannot develop RAW files of this camera, or the file is damaged; convert it to DNG", path.display())
}
/// The same version of the engine always, as long as the system has it: pictures do not change with an update, and nothing is downloaded while
/// a picture is wanted. Returns the version in use.
fn pin(f: &AnyObject) -> String {
    const WANT: [&str; 2] = ["8", "8.dng"];
    // SAFETY: getters of CIRAWFilter; the setter takes one of the versions that the first one lists.
    unsafe {
        let all: Option<Retained<NSArray<NSString>>> = msg_send![f, supportedDecoderVersions];
        if let Some(v) = all.iter().flat_map(|a| a.iter()).find(|v| WANT.contains(&v.to_string().as_str())) {
            let _: () = msg_send![f, setDecoderVersion: &*v];
        }
        let now: Option<Retained<NSString>> = msg_send![f, decoderVersion];
        now.map(|v| v.to_string()).unwrap_or_default()
    }
}
fn space() -> Result<CFRetained<CGColorSpace>> {
    // SAFETY: a constant name.
    let name: &CFString = unsafe { kCGColorSpaceExtendedLinearITUR_2020 };
    CGColorSpace::with_name(Some(name)).context("no linear Rec.2020 colour space")
}
struct Ci(Retained<AnyObject>);
// SAFETY: CIContext is documented to be safe to use from several threads.
unsafe impl Send for Ci {}
// SAFETY: see above.
unsafe impl Sync for Ci {}
impl std::ops::Deref for Ci {
    type Target = Retained<AnyObject>;
    fn deref(&self) -> &Retained<AnyObject> {
        &self.0
    }
}
fn context() -> Result<&'static Ci> {
    static C: OnceLock<Option<Ci>> = OnceLock::new();
    C.get_or_init(|| {
        let space = space().ok()?;
        // SAFETY: constant keys; a class method that makes a context of the default device.
        unsafe {
            let format = NSNumber::new_i32(kCIFormatRGBAh);
            let no = NSNumber::new_bool(false);
            let any: [&AnyObject; 3] = [&*(CFRetained::as_ptr(&space).as_ptr() as *const AnyObject), &format, &no];
            let o = NSDictionary::from_slices(&[kCIContextWorkingColorSpace, kCIContextWorkingFormat, kCIContextCacheIntermediates], &any);
            let c: Option<Retained<AnyObject>> = msg_send![class!(CIContext), contextWithOptions: &*o];
            c.map(Ci)
        }
    })
    .as_ref()
    .context("Core Image is not available")
}
/// Can this Mac develop RAW files of a camera? Cameras are called as their makers do in the file ("NIKON Z f").
pub fn supports(model: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    let want = plain(model);
    let c: &AnyClass = class!(CIRAWFilter);
    // SAFETY: class property, an array of strings.
    let all: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![c, supportedCameraModels] };
    !want.is_empty() && all.is_some_and(|a| a.iter().any(|m| plain(&m.to_string()).ends_with(&want)))
}
/// An error when the file ends before its picture data do: the engine would make up the rest without a word.
fn intact(path: &Path) -> Result<()> {
    let ext = file_ext(&path.to_string_lossy());
    if !TIFF.contains(&ext.as_str()) {
        return Ok(());
    }
    let f = super::track::File::open(path)?;
    pn_image::tiff::intact(f.len, &mut |at, b| f.read_into(at, b).is_ok()).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", path.display()))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_table_is_the_curve() {
        for to in [RawSpace::Intermediate, RawSpace::Nlog, RawSpace::Slog3, RawSpace::Acescct] {
            let (e, s) = (Encoder::new(to.id(), false), pn_color::space(to.id()));
            let mut x = -0.012f32;
            while x < 90.0 {
                let want = s.tf.encode(x as f64).clamp(0.0, 1.0);
                let got = (e.code(x) as f64).clamp(0.0, 1.0);
                // a step of 16 bits; N-Log is steep where it begins
                assert!((want - got).abs() < if x < -0.007 { 2e-3 } else { 2e-5 }, "{to:?} {x}: {got} instead of {want}");
                x += (x.abs() * 0.01).max(1e-5);
            }
            assert!(e.code(f32::NAN).clamp(0.0, 1.0) <= 1.0 && e.code(f32::INFINITY) == 1.0);
        }
    }
    #[test]
    fn cameras() {
        for m in ["NIKON Z f", "ILCE-7RM5"] {
            assert!(supports(m), "{m}");
        }
        assert!(!supports("") && !supports("No Such Camera 9"));
    }
}
