//! Camera RAW photographs (NEF, ARW, DNG, ProRAW, ...) through the system's RAW engine: developed to linear scene light in Rec.2020 without a tone
//! curve or gamut mapping, and encoded in a logarithmic space, so that a photograph enters the grade like log footage does.
use super::cf::url;
use super::pages::Pages;
use crate::*;
use objc2::ffi::NSInteger;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::{CFRetained, CFString, CFURL, CGRect, CGSize};
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceExtendedLinearITUR_2020};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use pn_model::{Develop, RawSpace};
use std::collections::BTreeMap;
use std::ffi::{c_int, c_void};

#[link(name = "CoreImage", kind = "framework")]
unsafe extern "C" {
    static kCIFormatRGBAh: c_int;
    static kCIContextWorkingColorSpace: &'static NSString;
    static kCIContextWorkingFormat: &'static NSString;
    static kCIContextCacheIntermediates: &'static NSString;
    static kCIContextMemoryLimit: &'static NSString;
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
/// What the engine says of a file: it takes it 50 ms to say it, and it is asked when a photo is imported, opened and developed.
#[derive(Clone, Debug)]
pub struct Known {
    pub w: u32,
    pub h: u32,
    pub kelvin: f32,
    pub tint: f32,
    pub engine: String,
    pub lens: bool,
    /// The light at which its sensor was full (1: diffuse white).
    pub full: f32,
}
pub fn known(path: &Path) -> Result<Known> {
    static K: parking_lot::Mutex<BTreeMap<u64, Known>> = parking_lot::Mutex::new(BTreeMap::new());
    let key = super::track::FileId::of(path)?.hash();
    if let Some(k) = K.lock().get(&key) {
        return Ok(k.clone());
    }
    let r = Raw::open(path)?;
    let k = Known { w: r.w, h: r.h, kelvin: r.kelvin, tint: r.tint, engine: r.engine.clone(), lens: r.lens, full: r.full() };
    let mut g = K.lock();
    if g.len() >= 20_000 {
        g.clear()
    }
    g.insert(key, k.clone());
    drop(g);
    // a photo that is opened to be developed is not opened again for it (one that is imported is not developed now: its engine would only take room)
    if !DEVELOPS.get() {
        return Ok(k);
    }
    let old = {
        let mut g = FRESH.lock();
        g.push((key, std::time::Instant::now(), r));
        (g.len() > FRESH_MOST).then(|| g.remove(0))
    };
    watch();
    drop(old);
    Ok(k)
}
/// Engines that were opened to say what their file is (`known`), until it is developed: so that a photo is opened once. Not for long, as those of `KEPT`, and
/// the newest of them; one that has not developed anything holds little more than its file.
static FRESH: parking_lot::Mutex<Vec<(u64, std::time::Instant, Raw)>> = parking_lot::Mutex::new(vec![]);
const FRESH_MOST: usize = 8;
thread_local! {
    /// What is asked of a photo on this thread now is asked because it is developed next.
    static DEVELOPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Asks what photos are (`known`) that are developed next: the engines that are opened for it wait for their development.
pub fn developed_next<T>(f: impl FnOnce() -> T) -> T {
    let was = DEVELOPS.replace(true);
    let r = f();
    DEVELOPS.set(was);
    r
}
/// The engine that `known` opened for this file, if it is there.
fn fresh(key: u64) -> Option<Raw> {
    let mut g = FRESH.lock();
    g.iter().position(|k| k.0 == key).map(|i| g.remove(i).2)
}
/// Files that the engine opened, for tests: once a photo, also when what it is was asked before it is developed.
#[cfg(test)]
static OPENED: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(vec![]);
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
        sparing();
        intact(path)?;
        let _p = perf::scope("media.open_raw");
        autoreleasepool(|_| {
            let u: CFRetained<CFURL> = url(path)?;
            // SAFETY: CFURL is NSURL; a class method that returns nil for what it cannot read.
            let filter: Option<Retained<AnyObject>> = unsafe { msg_send![class!(CIRAWFilter), filterWithImageURL: &*(CFRetained::as_ptr(&u).as_ptr() as *const AnyObject)] };
            Raw::of(path, filter)
        })
    }
    /// The same to be developed: what takes the engine long to unpack is unpacked for it.
    pub fn to_develop(path: &Path) -> Result<Raw> {
        match unpacked(path) {
            Ok(Some((d, kind))) => match autoreleasepool(|_| {
                let _p = perf::scope("media.open_raw");
                let (d, hint) = (d.data(), NSString::from_str(kind));
                // SAFETY: a class method that returns nil for what it cannot read; it keeps the data.
                let filter: Option<Retained<AnyObject>> = unsafe { msg_send![class!(CIRAWFilter), filterWithImageData: &*d, identifierHint: &*hint] };
                Raw::of(path, filter)
            }) {
                Ok(r) => return Ok(r),
                Err(e) => logw!("media", "{}: {e:#}; the system unpacks it", path.display()),
            },
            Ok(None) => {}
            // (what is damaged there the engine has to say)
            Err(e) => logd!("media", "{}: {e:#}", path.display()),
        }
        if let Some(r) = super::track::FileId::of(path).ok().and_then(|id| fresh(id.hash())) {
            return Ok(r);
        }
        Raw::open(path)
    }
    fn of(path: &Path, filter: Option<Retained<AnyObject>>) -> Result<Raw> {
        #[cfg(test)]
        OPENED.lock().push(path.to_path_buf());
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
        // what the sensor holds above diffuse white is kept as it is: with more of this the engine takes the tone curve that a DNG may hold back out of its highlights, which
        // were never put through it (as it did until 0.4, which photos of then keep)
        set(f, sel!(setExtendedDynamicRangeAmount:), if d.curve_out { 2f32 } else { 0f32 });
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
            // (a whole one of 60 megapixels takes a gigabyte: one after the other)
            static WHOLE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
            let _whole = (w as usize * h as usize > 40_000_000).then(|| WHOLE.lock());
            let context = CONTEXTS[match d.reduce { 0 | 1 => 2, 2 | 3 => 1, _ => 0 }].one()?;
            let space = space()?;
            let _p = perf::scope("media.develop_raw");
            // SAFETY: the buffer holds h rows of `row` bytes (checked above); the call returns when it is written.
            unsafe {
                let _: () = msg_send![
                    &***context,
                    render: &*image,
                    toBitmap: out.as_mut_ptr() as *mut c_void,
                    rowBytes: row as NSInteger,
                    bounds: bounds,
                    format: kCIFormatRGBAh,
                    colorSpace: &*space
                ];
                // (what it was developed in is as large as the sensor, also where the picture is small)
                if self.w as usize * self.h as usize > LARGE {
                    let _: () = msg_send![&***context, clearCaches];
                }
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
    /// The light at which its sensor was full.
    fn full(&self) -> f32 {
        get::<f32>(&self.filter, sel!(baselineExposure)).exp2()
    }
    /// Linear light, as it was when the sensor saw it.
    pub fn light(&self, d: &Develop) -> Result<crate::Light> {
        use rayon::prelude::*;
        let (w, h) = self.size(d);
        let (w, h) = (w as usize, h as usize);
        let mut b = vec![0u8; w * 8 * h];
        self.develop(d, &mut b, w * 8)?;
        let px = b.as_chunks::<8>().0.par_iter().map(|c| [0, 2, 4].map(|i| half::f16::from_le_bytes([c[i], c[i + 1]]))).collect();
        let full = self.full() * (d.exposure as f32 / 100.0).exp2();
        let (kelvin, tint) = if d.kelvin > 0 { (d.kelvin as f32, d.tint as f32 / 10.0) } else { (self.kelvin, self.tint) };
        Ok(crate::Light { w, h, px, full, kelvin, tint })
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
    /// The table around black (`STEPS + 2` entries), the one above, and two of 1.0 for what lies beyond.
    all: Vec<f32>,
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
    /// None: the pictures are in that space already. (The tables of a space are made once: 40 000 values of its curve.)
    fn of(d: &Develop) -> Option<std::sync::Arc<Encoder>> {
        static MADE: parking_lot::Mutex<Vec<(String, bool, std::sync::Arc<Encoder>)>> = parking_lot::Mutex::new(vec![]);
        let (id, linear) = (d.space_id(), d.space == RawSpace::Linear);
        let s = pn_color::space(&id);
        if linear && s.gamut == pn_color::Gamut::Rec2020 {
            return None;
        }
        let mut g = MADE.lock();
        if let Some(e) = g.iter().find(|e| e.0 == id && e.1 == linear) {
            return Some(e.2.clone());
        }
        let e = std::sync::Arc::new(Encoder::new(&id, linear));
        g.push((id, linear, e.clone()));
        Some(e)
    }
    fn new(to: &str, linear: bool) -> Encoder {
        let s = pn_color::space(to);
        let n = (OCTAVES << (23 - SHIFT)) + 2;
        let low = (0..STEPS + 2).map(|i| s.tf.encode((i as f64 / STEPS as f64 * 2.0 - 1.0) * EVEN as f64) as f32);
        let high = (0..n).map(|i| s.tf.encode(f32::from_bits(FIRST + (i << SHIFT)) as f64) as f32);
        Encoder { m: pn_color::Gamut::Rec2020.to(s.gamut).0.map(|v| v as f32), all: low.chain(high).chain([1.0, 1.0]).collect(), linear }
    }
    fn code(&self, x: f32) -> f32 {
        let lerp = |t: &[f32], i: usize, k: f32| t[i] + (t[i + 1] - t[i]) * k;
        let (low, high) = self.all.split_at(STEPS + 2);
        if x < EVEN {
            let at = ((x + EVEN) * (STEPS as f32 / (2.0 * EVEN))).max(0.0);
            return lerp(low, at as usize, at.fract());
        }
        // what is no number is as bright as it gets
        let b = x.to_bits().wrapping_sub(FIRST);
        if b >= OCTAVES << 23 {
            return 1.0;
        }
        lerp(high, (b >> SHIFT) as usize, (b & ((1 << SHIFT) - 1)) as f32 / (1 << SHIFT) as f32)
    }
    /// Half float pixels become 16-bit ones in place: by fours in the vector unit where it is there, the same values as one at a time.
    fn row(&self, r: &mut [u8]) {
        #[cfg(target_arch = "aarch64")]
        if !self.linear {
            let c = super::quick::Curve { m: &self.m, t: &self.all, low: STEPS + 2, even: EVEN, steps: STEPS, first: FIRST, octaves: OCTAVES };
            let done = super::quick::log_codes(&c, r);
            return self.row_plain(&mut r[done * 8..]);
        }
        self.row_plain(r)
    }
    /// One pixel after the other.
    fn row_plain(&self, r: &mut [u8]) {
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
// SAFETY: an object of one photo, changed by one thread at a time: whoever develops has taken it out of `KEPT`.
unsafe impl Send for Raw {}
/// Engines that have read their photo: another light or size of it is made in a fifth of the time. A file is mapped as long as its engine is there, and a card
/// that is mapped cannot be taken out: so not for long.
static KEPT: parking_lot::Mutex<(Vec<(u64, std::time::Instant, Raw)>, bool)> = parking_lot::Mutex::new((vec![], false));
/// The photo that is looked at, and the two that were developed after it; only the last one where memory is short (one of 60 MP has 250 MB).
static KEEP: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| if sys::physical_memory() >= 30 << 30 { 3 } else { 1 });
const KEEP_FOR: std::time::Duration = std::time::Duration::from_secs(10);
/// Develops a photo: with the engine that has read it, if there is one. `again`: it is likely that the same photo is wanted once more.
pub fn with<T>(path: &Path, d: &Develop, again: bool, make: impl FnOnce(&Raw) -> Result<T>) -> Result<T> {
    // (what was set once cannot be taken back: an engine is of those that leave the same to the camera)
    let own = [d.kelvin == 0, d.noise.is_none(), d.sharpness.is_none(), d.lens.is_none()].iter().fold(0u64, |a, b| a << 1 | *b as u64);
    let key = super::track::FileId::of(path)?.hash() ^ own;
    let had = {
        let mut g = KEPT.lock();
        g.0.iter().position(|k| k.0 == key).map(|i| g.0.remove(i).2)
    };
    let again = again || had.is_some();
    let r = match had {
        Some(r) => r,
        None => Raw::to_develop(path)?,
    };
    let out = make(&r)?;
    if !again {
        return Ok(out);
    }
    let old = {
        let mut g = KEPT.lock();
        g.0.push((key, std::time::Instant::now(), r));
        (g.0.len() > *KEEP).then(|| g.0.remove(0))
    };
    watch();
    drop(old);
    Ok(out)
}
/// Somebody lets go of the engines that are kept, when nobody needed them for a while.
fn watch() {
    let mut g = KEPT.lock();
    if !std::mem::replace(&mut g.1, true) {
        // (letting go of one takes locks of the engine that whoever looks at a photo waits for)
        sys::spawn("pn.media.raw", sys::Qos::UserInitiated, forget);
    }
}
/// Those that nobody needed for a while go.
fn forget() {
    loop {
        std::thread::sleep(KEEP_FOR / 5);
        let mut g = KEPT.lock();
        let (on, over): (Vec<_>, Vec<_>) = std::mem::take(&mut g.0).into_iter().partition(|k| k.1.elapsed() < KEEP_FOR);
        g.0 = on;
        let mut f = FRESH.lock();
        let (fresh, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut *f).into_iter().partition(|k| k.1.elapsed() < KEEP_FOR);
        *f = fresh;
        g.1 = !g.0.is_empty() || !f.is_empty();
        let more = g.1;
        drop((f, g));
        drop((over, gone));
        if !more {
            return;
        }
    }
}
/// All of them, at once.
pub fn forget_all() {
    let all = (std::mem::take(&mut KEPT.lock().0), std::mem::take(&mut *FRESH.lock()));
    drop(all)
}
/// Photos that are developed at a time: more of them take as long , and each takes some hundred megabytes.
static AT_ONCE: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| if sys::physical_memory() >= 30 << 30 { 4 } else { 2 });
#[derive(Default)]
struct Turns {
    /// Photos that are being developed: never one twice at a time, or a new engine would have to read it again.
    running: Vec<u64>,
    /// Who waits for which photo, the newest last.
    waiting: Vec<(u64, u64)>,
    count: u64,
}
pub struct Line(parking_lot::Mutex<Turns>, parking_lot::Condvar);
static LINE: Line = Line::new();
/// It is the turn of a photo, until this is dropped.
pub struct Turn(&'static Line, u64);
impl Drop for Turn {
    fn drop(&mut self) {
        let mut g = self.0.0.lock();
        if let Some(i) = g.running.iter().position(|k| *k == self.1) {
            g.running.remove(i);
        }
        drop(g);
        self.0.1.notify_all();
    }
}
/// Waits for the turn of a photo, the newest first; None: nobody wants it any more.
pub fn turn(photo: u64, wanted: &dyn Fn() -> bool) -> Option<Turn> {
    LINE.turn(photo, wanted)
}
impl Line {
    const fn new() -> Line {
        Line(parking_lot::Mutex::new(Turns { running: vec![], waiting: vec![], count: 0 }), parking_lot::Condvar::new())
    }
    fn turn(&'static self, photo: u64, wanted: &dyn Fn() -> bool) -> Option<Turn> {
        let mut g = self.0.lock();
        g.count += 1;
        let me = (g.count, photo);
        g.waiting.push(me);
        loop {
            let on = parking_lot::MutexGuard::unlocked(&mut g, wanted);
            let next = g.waiting.iter().rfind(|w| !g.running.contains(&w.1)).copied();
            if !on || g.running.len() < *AT_ONCE && next == Some(me) {
                g.waiting.retain(|w| *w != me);
                if on {
                    g.running.push(photo)
                }
                drop(g);
                // (the next one may be let in as well)
                self.1.notify_all();
                // (made only then: one that is dropped gives the turn of a photo back)
                return on.then(|| Turn(self, photo));
            }
            self.1.wait_for(&mut g, std::time::Duration::from_millis(20));
        }
    }
}
/// Enough of a file to know how its sensor data are stored.
const HEAD: u64 = 1 << 20;
/// A file of which the sensor data are unpacked here (`cdng::sony`), as if it had none that are packed, or whose number of them is set right (`cdng::miscounted`); and its kind, for the engine.
fn unpacked(path: &Path) -> Result<Option<(Pages, &'static str)>> {
    let ext = file_ext(&path.to_string_lossy());
    if !matches!(ext.as_str(), "arw" | "dng") {
        return Ok(None);
    }
    intact(path)?;
    let f = super::track::File::open(path)?;
    let head = f.read(0, f.len.min(HEAD).max(1) as usize)?;
    let count = if ext == "dng" { super::cdng::miscounted(head.bytes(), f.len) } else { None };
    if count.is_none() && (ext == "dng" || !super::cdng::sony::packed(head.bytes())) {
        return Ok(None);
    }
    let _p = perf::scope("media.unpack_raw");
    ensure!(f.len <= pn_base::bounded::PICTURE, "{} is too large for a photo", path.display());
    let mut all = Pages::new(f.len as usize)?;
    let (part, read) = (all.len().div_ceil(4), parking_lot::Mutex::new(Ok(())));
    std::thread::scope(|s| {
        for (i, to) in all.chunks_mut(part).enumerate() {
            let (f, read) = (&f, &read);
            s.spawn(move || if let Err(e) = f.read_into((i * part) as u64, to) { *read.lock() = Err(e) });
        }
    });
    read.into_inner()?;
    if let Some((at, n)) = count {
        all.get_mut(at..at + n.len()).context("the file changes while it is read")?.copy_from_slice(&n);
        return Ok(Some((all, "com.adobe.raw-image")));
    }
    Ok(super::cdng::sony::unpacked(&all, Pages::new)?.map(|d| (d, "com.sony.arw-raw-image")))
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
/// Where photos are developed. One context does one photo after the other, however many ask, so there are some, each of one photo at a time: four photos take a third of
/// the time that they took. They stay: the system goes on knowing one that is gone, and then a photo has the wrong lower half now and then (as it has in contexts without a limit).
struct Contexts {
    /// Megabytes that a photo is developed in. With more it takes as long.
    most: i32,
    /// Those that nobody has, and how many there are.
    free: parking_lot::Mutex<(Vec<Ci>, usize)>,
    back: parking_lot::Condvar,
}
/// Of photos for small pictures, where less memory takes no longer, of those for a window, and of whole ones. (A photo is made in parts where it does not fit, and where those meet a thousandth of its
/// values are others: so that it is always the same one, its size says where it is made.)
static CONTEXTS: [Contexts; 3] = [Contexts::new(128), Contexts::new(256), Contexts::new(512)];
impl Contexts {
    const fn new(most: i32) -> Contexts {
        Contexts { most, free: parking_lot::Mutex::new((vec![], 0)), back: parking_lot::Condvar::new() }
    }
    /// The one that was used last, if it is free: what it keeps is there already.
    fn one(&'static self) -> Result<Lent> {
        let mut g = self.free.lock();
        loop {
            if let Some(c) = g.0.pop() {
                return Ok(Lent(self, Some(c)));
            }
            if g.1 < *AT_ONCE {
                g.1 += 1;
                drop(g);
                let lent = Lent(self, new_context(self.most));
                ensure!(lent.1.is_some(), "Core Image is not available");
                return Ok(lent);
            }
            self.back.wait(&mut g)
        }
    }
}
struct Lent(&'static Contexts, Option<Ci>);
impl std::ops::Deref for Lent {
    type Target = Ci;
    fn deref(&self) -> &Ci {
        self.1.as_ref().expect("there as long as it is lent")
    }
}
impl Drop for Lent {
    fn drop(&mut self) {
        let mut g = self.0.free.lock();
        match self.1.take() {
            Some(c) => g.0.push(c),
            None => g.1 -= 1,
        }
        drop(g);
        self.0.back.notify_one();
    }
}
/// Core Image keeps every surface that it worked in for more than a second, for the next photo that needs one of that size, whatever it is asked (`clearCaches`): 4 to 5 GB of them
/// while many photos are written. This setting of its own, which it reads when it is used for the first time, says how many bytes of them it keeps; it takes no longer then. Apple documents it
/// nowhere, and nothing depends on it: a system that does not know it keeps what it keeps, and the pictures are the same, bit for bit . 0: as without it.
const SURFACES: (&str, &str) = ("CI_SURFACE_CACHE_CAPACITY", "1073741824");
pub fn sparing() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os(SURFACES.0).is_none() {
            // SAFETY: a program calls it before it has threads (`main`). Where nobody did (tests), once before the first context: the system's own functions that read and
            // write the environment take turns, and nobody has a pointer to a value that is new.
            unsafe { std::env::set_var(SURFACES.0, SURFACES.1) }
        }
    })
}
fn new_context(most: i32) -> Option<Ci> {
    sparing();
    let space = space().ok()?;
    // SAFETY: constant keys; a class method that makes a context of the default device.
    unsafe {
        let format = NSNumber::new_i32(kCIFormatRGBAh);
        let no = NSNumber::new_bool(false);
        let most = NSNumber::new_i32(most);
        let any: [&AnyObject; 4] = [&*(CFRetained::as_ptr(&space).as_ptr() as *const AnyObject), &format, &no, &most];
        let o = NSDictionary::from_slices(&[kCIContextWorkingColorSpace, kCIContextWorkingFormat, kCIContextCacheIntermediates, kCIContextMemoryLimit], &any);
        let c: Option<Retained<AnyObject>> = msg_send![class!(CIContext), contextWithOptions: &*o];
        c.map(Ci)
    }
}
/// Pixels from which on what a photo was developed in is given back at once: else it is kept for two seconds.
const LARGE: usize = 12_000_000;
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
    /// Photos that nobody wants any more (a hand that goes past them) take no turn, and give none back, neither their own nor that of one who develops the same photo:
    /// those after them are developed.
    #[test]
    fn photos_that_are_passed_by_keep_nobody_waiting() {
        let line: &'static Line = Box::leak(Box::new(Line::new()));
        for _ in 0..3 {
            assert!(line.turn(1, &|| false).is_none());
        }
        let since = std::time::Instant::now();
        let held: Vec<Turn> = (0..*AT_ONCE as u64).map(|k| line.turn(k, &|| since.elapsed().as_secs() < 10).expect("a turn")).collect();
        assert!(line.turn(0, &|| false).is_none());
        assert_eq!(line.0.lock().running.len(), *AT_ONCE);
        drop(held);
        assert!(line.0.lock().running.is_empty());
    }
    /// A context has one photo at a time, there are no more than photos are developed at a time, and it is the same one again: one that is gone makes wrong pictures.
    #[test]
    fn a_context_has_one_photo_and_stays() {
        let all: &'static Contexts = Box::leak(Box::new(Contexts::new(64)));
        let own = |c: &Lent| Retained::as_ptr(&**c) as usize;
        let mut lent: Vec<Lent> = (0..*AT_ONCE).map(|_| all.one().unwrap()).collect();
        let mut had: Vec<usize> = lent.iter().map(own).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(own(&all.one().unwrap())).unwrap());
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err(), "more than so many at a time");
        let last = own(&lent[0]);
        drop(lent.remove(0));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(20)), Ok(last));
        drop(lent);
        let mut again: Vec<usize> = (0..*AT_ONCE).map(|_| all.one().unwrap()).collect::<Vec<_>>().iter().map(own).collect();
        (had.sort_unstable(), again.sort_unstable());
        had.dedup();
        assert!(had == again && had.len() == *AT_ONCE, "{had:?} and {again:?}");
    }
    /// A file whose sensor data are unpacked here is the same picture as one that the engine unpacks, to the last bit.
    #[test]
    fn unpacked_here_it_is_the_same_picture() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
        let all: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| file_ext(&p.to_string_lossy()) == "arw").collect();
        let v: Vec<_> = all.iter().filter(|f| unpacked(f).unwrap().is_some()).collect();
        for f in &v {
            let d = Develop { reduce: 4, ..Default::default() };
            let (a, b) = (Raw::open(f).unwrap().image(&d).unwrap(), Raw::to_develop(f).unwrap().image(&d).unwrap());
            assert_eq!((a.w, a.h), (b.w, b.h));
            let other = a.px.iter().zip(&b.px).filter(|(p, q)| p != q).count();
            assert!(other == 0 && a.px.iter().any(|p| p[1] > 0.3), "{}: {other} of {} pixels", f.display(), a.px.len());
        }
        assert!(all.is_empty() || !v.is_empty(), "one without a loss")
    }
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
    /// A photo is opened by the engine once when it is opened and developed (what it is is asked first), and the facts are those of the engine that develops it;
    /// once when it is imported, and then nothing of it waits. Sony's packed files are opened again: they are developed from what is unpacked here.
    #[test]
    fn a_photo_is_opened_once() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
        let tmp = std::env::temp_dir().join(format!("pounce-once-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut seen = 0;
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_raw(p) && file_ext(&p.to_string_lossy()) != "arw") {
            // (a copy: no other test has asked what it is)
            let p = tmp.join(f.file_name().unwrap());
            std::fs::copy(&f, &p).unwrap();
            let d = crate::Decode { raw: Develop { reduce: 8, ..Default::default() }, ..Default::default() };
            // opened and developed as a picture of an album is, where nothing was asked of it before
            let src = super::super::open_video(&p, 0, crate::OpenOptions { decode: d, ..Default::default() }).unwrap();
            let pic = src.get(0).unwrap();
            let k = known(&p).unwrap();
            assert!((src.info().width, src.info().height) == (k.w, k.h) && pic.pb.width() == k.w / 8, "{}: {}x{}, {}", f.display(), k.w, k.h, pic.pb.width());
            assert_eq!(OPENED.lock().iter().filter(|o| **o == p).count(), 1, "{}", f.display());
            drop((pic, src));
            // imported: once, and nothing waits after it
            let q = tmp.join(format!("in-{}", f.file_name().unwrap().to_string_lossy()));
            std::fs::copy(&f, &q).unwrap();
            let info = super::super::probe_as(&q, &d).unwrap();
            assert!((info.video[0].width, info.video[0].height) == (k.w, k.h) && OPENED.lock().iter().filter(|o| **o == q).count() == 1, "{}", f.display());
            assert!(!FRESH.lock().iter().any(|x| super::super::track::FileId::of(&q).is_ok_and(|id| id.hash() == x.0)), "{}", f.display());
            std::fs::remove_file(&q).unwrap();
            std::fs::remove_file(&p).unwrap();
            seen += 1;
        }
        std::fs::remove_dir_all(&tmp).unwrap();
        assert!(seen > 0 || !dir.exists(), "no photo of media/photos");
    }
    /// Rows of half floats become the same codes by fours as one pixel at a time, also where values are none, endless, below black or beyond the tables,
    /// in every space that photos are developed in; and in a fraction of the instructions.
    #[test]
    fn rows_are_coded_as_one_pixel_at_a_time() {
        let v = super::super::quick::tests::hard();
        let halves: Vec<u8> = (0..4099 * 4).flat_map(|i| half::f16::from_f32(v[i % v.len()]).to_le_bytes()).collect();
        for to in [RawSpace::Intermediate, RawSpace::Nlog, RawSpace::Slog3, RawSpace::Acescct] {
            let e = Encoder::new(to.id(), false);
            for n in [1usize, 3, 4, 63, 64, 65, 4099] {
                let (mut a, mut b) = (halves[..n * 8].to_vec(), halves[..n * 8].to_vec());
                e.row_plain(&mut a);
                e.row(&mut b);
                assert!(a == b, "{to:?}, {n} pixels: {} bytes differ", a.iter().zip(&b).filter(|(p, q)| p != q).count());
            }
        }
        let e = Encoder::new(RawSpace::Intermediate.id(), false);
        let (plain, quick) = (super::super::quick::tests::cost(|| e.row_plain(&mut halves.clone())), super::super::quick::tests::cost(|| e.row(&mut halves.clone())));
        println!("4099 pixels: {quick} instructions, one at a time {plain}");
        assert!(plain == 0 || quick * 2 < plain, "{quick} instructions, one at a time {plain}");
    }
    /// So many at a time; of those that wait the newest is next, and who is not waited for any more leaves the line.
    #[test]
    fn the_newest_photo_is_developed_first() {
        use std::sync::atomic::{AtomicBool, Ordering::*};
        let line: &'static Line = Box::leak(Box::new(Line::new()));
        let mut running: Vec<Turn> = (0..*AT_ONCE as u64).map(|k| line.turn(100 + k, &|| true).expect("there is room")).collect();
        static GONE: AtomicBool = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let waits = |n: usize| {
            let tx = tx.clone();
            let before = line.0.lock().waiting.len();
            std::thread::spawn(move || {
                let t = line.turn(n as u64, &|| n != 2 || !GONE.load(SeqCst));
                tx.send((n, t.is_some())).unwrap();
                drop(t)
            });
            let t = std::time::Instant::now();
            while line.0.lock().waiting.len() == before {
                assert!(t.elapsed().as_secs() < 20);
                std::thread::yield_now()
            }
        };
        (0..4).for_each(waits);
        let next = || rx.recv_timeout(std::time::Duration::from_secs(20)).expect("somebody's turn");
        assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err(), "more than so many at a time");
        GONE.store(true, SeqCst);
        assert_eq!(next(), (2, false));
        running.pop();
        assert_eq!([next(), next(), next()], [(3, true), (1, true), (0, true)]);
        drop(running);
        assert!(line.0.lock().running.is_empty() && line.0.lock().waiting.is_empty());
        // one photo is not developed twice at a time, and nobody else waits for that
        let a = line.turn(7, &|| true).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(line.turn(7, &|| true).is_some()).unwrap());
        while line.0.lock().waiting.is_empty() {
            std::thread::yield_now()
        }
        drop(line.turn(8, &|| true).unwrap());
        assert!(rx.try_recv().is_err());
        drop(a);
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(20)), Ok(true));
    }
    #[test]
    fn cameras() {
        for m in ["NIKON Z f", "ILCE-7RM5"] {
            assert!(supports(m), "{m}");
        }
        assert!(!supports("") && !supports("No Such Camera 9"));
    }
}
