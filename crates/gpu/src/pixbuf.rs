//! CVPixelBuffer wrapper and zero-copy Metal views of its planes.
use crate::*;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_video::*;
use parking_lot::Condvar;
use std::ptr::NonNull;

/// Shared, immutable pixel buffer (IOSurface backed): the result of a decoder or of `NewPixelBuffer::freeze`. Cheap to clone.
#[derive(Clone)]
pub struct PixelBuffer(CFRetained<CVPixelBuffer>);
// SAFETY: CVPixelBuffer is a thread-safe CF object; contents are only read (see `from_cf`). CPU access goes through locked maps.
unsafe impl Send for PixelBuffer {}
unsafe impl Sync for PixelBuffer {}

/// A pixel buffer that is still being filled: by the CPU (`map_write`) or by GPU commands (`texture`). It has one owner, so nobody can read what
/// is being written:
/// ```compile_fail
/// let a = pn_gpu::PixelBuffer::new(4, 4, pn_gpu::fourcc(b"BGRA")).unwrap();
/// let b = a.clone();
/// ```
/// ```compile_fail
/// let a = pn_gpu::PixelBuffer::new(4, 4, pn_gpu::fourcc(b"BGRA")).unwrap();
/// a.freeze().map_write(0, |_, _| ());
/// ```
///
/// `freeze` waits for the GPU commands that write it, and commands recorded later through textures taken before are not run: nobody who has a
/// `PixelBuffer` (an encoder that reads it by DMA, say) sees it change.
pub struct NewPixelBuffer(PixelBuffer, Arc<Writers>);

/// Command buffers that use a picture under construction, and whether it is finished.
#[derive(Default)]
pub(crate) struct Writers {
    m: Mutex<(usize, bool)>,
    none: Condvar,
}
/// One of them, until the GPU has finished it or it is dropped.
pub(crate) struct Writing(Arc<Writers>);
impl Drop for Writing {
    fn drop(&mut self) {
        self.0.m.lock().0 -= 1;
        self.0.none.notify_all();
    }
}
impl Writers {
    /// None when the picture is finished.
    pub(crate) fn begin(self: &Arc<Self>) -> Option<Writing> {
        let mut g = self.m.lock();
        if g.1 {
            return None;
        }
        g.0 += 1;
        Some(Writing(self.clone()))
    }
    /// Waits for the GPU. The system ends commands that hang long before this gives up, so only commands that nobody committed are left.
    fn settle(&self, finished: bool) {
        let mut g = self.m.lock();
        while g.0 > 0 {
            let late = self.none.wait_for(&mut g, std::time::Duration::from_secs(30)).timed_out();
            assert!(!late || g.0 == 0, "commands that write a picture were recorded but never committed");
        }
        g.1 |= finished;
    }
}

pub const fn fourcc(s: &[u8; 4]) -> u32 {
    (s[0] as u32) << 24 | (s[1] as u32) << 16 | (s[2] as u32) << 8 | s[3] as u32
}
pub fn fourcc_str(c: u32) -> String {
    c.to_be_bytes().iter().map(|b| if b.is_ascii_graphic() || *b == b' ' { *b as char } else { '?' }).collect()
}
/// Base address of a plane stays valid while this lives.
struct Mapped<'a>(&'a CVPixelBuffer, CVPixelBufferLockFlags);
impl<'a> Mapped<'a> {
    fn new(b: &'a CVPixelBuffer, flags: CVPixelBufferLockFlags) -> Result<Mapped<'a>> {
        // SAFETY: a live buffer; paired with the unlock in Drop.
        let r = unsafe { CVPixelBufferLockBaseAddress(b, flags) };
        ensure!(r == 0, "cannot lock pixel buffer ({r})");
        Ok(Mapped(b, flags))
    }
    /// Address, length in bytes and bytes per row.
    fn plane(&self, i: usize) -> Result<(*mut u8, usize, usize)> {
        let b = self.0;
        let n = CVPixelBufferGetPlaneCount(b);
        ensure!(i < n.max(1), "plane {i} of {}", n.max(1));
        let (p, bpr, h) = if n == 0 {
            (CVPixelBufferGetBaseAddress(b), CVPixelBufferGetBytesPerRow(b), CVPixelBufferGetHeight(b))
        } else {
            (CVPixelBufferGetBaseAddressOfPlane(b, i), CVPixelBufferGetBytesPerRowOfPlane(b, i), CVPixelBufferGetHeightOfPlane(b, i))
        };
        ensure!(!p.is_null(), "pixel buffer has no CPU mapping");
        Ok((p as *mut u8, bpr * h, bpr))
    }
}
impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: locked in `new` with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, self.1) };
    }
}
impl PixelBuffer {
    /// # Safety
    /// Nobody writes the buffer any more.
    pub unsafe fn from_cf(p: CFRetained<CVPixelBuffer>) -> Self {
        PixelBuffer(p)
    }
    pub fn cf(&self) -> &CVPixelBuffer {
        &self.0
    }
    pub fn width(&self) -> u32 {
        CVPixelBufferGetWidth(&self.0) as u32
    }
    pub fn height(&self) -> u32 {
        CVPixelBufferGetHeight(&self.0) as u32
    }
    pub fn format(&self) -> u32 {
        CVPixelBufferGetPixelFormatType(&self.0)
    }
    pub fn planes(&self) -> usize {
        CVPixelBufferGetPlaneCount(&self.0)
    }
    pub fn plane_size(&self, i: usize) -> (u32, u32) {
        if self.planes() == 0 {
            (self.width(), self.height())
        } else {
            (CVPixelBufferGetWidthOfPlane(&self.0, i) as u32, CVPixelBufferGetHeightOfPlane(&self.0, i) as u32)
        }
    }
    /// Allocate an IOSurface-backed, Metal-compatible buffer to be filled.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(w: u32, h: u32, format: u32) -> Result<NewPixelBuffer> {
        let attrs = metal_attributes();
        let mut out: *mut CVPixelBuffer = std::ptr::null_mut();
        // SAFETY: out is a valid pointer; attrs is a valid CFDictionary.
        let r = unsafe { CVPixelBufferCreate(None, w as usize, h as usize, format, Some(attrs.as_opaque()), NonNull::from(&mut out)) };
        ensure!(r == 0, "CVPixelBufferCreate {}x{} '{}' failed ({r})", w, h, fourcc_str(format));
        // SAFETY: create rule — we own the only reference.
        Ok(unsafe { NewPixelBuffer::from_cf(CFRetained::from_raw(NonNull::new(out).context("null pixel buffer")?)) })
    }
    /// CPU read access: f(plane bytes, bytes_per_row).
    pub fn map_read<R>(&self, plane: usize, f: impl FnOnce(&[u8], usize) -> R) -> Result<R> {
        let m = Mapped::new(&self.0, CVPixelBufferLockFlags::ReadOnly)?;
        let (p, len, bpr) = m.plane(plane)?;
        // SAFETY: the slice covers exactly the plane while it is locked; frozen buffers are not written.
        Ok(f(unsafe { std::slice::from_raw_parts(p, len) }, bpr))
    }
    /// Zero-copy Metal texture of a plane, to be read by GPU commands. `fmt` must match the plane layout (see `plane_format`).
    pub fn texture(&self, plane: usize, f: Fmt) -> Result<Tex> {
        gpu().tex_cache.wrap(self, plane, f, None)
    }
    /// Metal format for each plane of the pixel formats Pounce decodes to; None = not directly sampleable.
    pub fn plane_format(format: u32, plane: usize) -> Option<Fmt> {
        let c = format.to_be_bytes();
        Some(match &c {
            b"420v" | b"420f" | b"422v" | b"422f" | b"444v" | b"444f" => {
                if plane == 0 {
                    Fmt::R8Unorm
                } else {
                    Fmt::RG8Unorm
                }
            }
            b"x420" | b"xf20" | b"x422" | b"xf22" | b"x444" | b"xf44" | b"sv22" | b"sv44" => {
                if plane == 0 {
                    Fmt::R16Unorm
                } else {
                    Fmt::RG16Unorm
                }
            }
            b"v0a8" if plane == 2 => Fmt::R8Unorm,
            b"v0a8" if plane == 0 => Fmt::R8Unorm,
            b"v0a8" => Fmt::RG8Unorm,
            b"s4as" if plane == 1 => Fmt::RG16Unorm,
            b"s4as" => Fmt::R16Unorm,
            b"BGRA" => Fmt::BGRA8Unorm,
            b"RGhA" => Fmt::RGBA16Float,
            b"RGfA" => Fmt::RGBA32Float,
            b"l64r" => Fmt::RGBA16Unorm,
            b"l10r" => Fmt::BGR10A2Unorm,
            b"L008" => Fmt::R8Unorm,
            b"L00f" => Fmt::R32Float,
            b"bp16" | b"bp64" => Fmt::R16Unorm,
            _ => return None,
        })
    }
}
impl NewPixelBuffer {
    /// # Safety
    /// `p` is the only reference to the buffer that anybody reads or writes through.
    pub unsafe fn from_cf(p: CFRetained<CVPixelBuffer>) -> Self {
        NewPixelBuffer(PixelBuffer(p), Arc::default())
    }
    pub fn width(&self) -> u32 {
        self.0.width()
    }
    pub fn height(&self) -> u32 {
        self.0.height()
    }
    pub fn format(&self) -> u32 {
        self.0.format()
    }
    pub fn planes(&self) -> usize {
        self.0.planes()
    }
    pub fn plane_size(&self, i: usize) -> (u32, u32) {
        self.0.plane_size(i)
    }
    /// CPU write access: f(plane bytes, bytes_per_row). Waits for GPU commands that use it.
    pub fn map_write<R>(&mut self, plane: usize, f: impl FnOnce(&mut [u8], usize) -> R) -> Result<R> {
        self.1.settle(false);
        let m = Mapped::new(self.0.cf(), CVPixelBufferLockFlags(0))?;
        let (p, len, bpr) = m.plane(plane)?;
        // SAFETY: the slice covers exactly the plane while it is locked; &mut self is the only way to the contents before `freeze`.
        Ok(f(unsafe { std::slice::from_raw_parts_mut(p, len) }, bpr))
    }
    /// CPU write access to all planes at once: f(plane bytes, bytes per row). Waits for GPU commands that use it.
    pub fn map_write_all<R>(&mut self, f: impl FnOnce(&mut [(&mut [u8], usize)]) -> R) -> Result<R> {
        self.1.settle(false);
        let m = Mapped::new(self.0.cf(), CVPixelBufferLockFlags(0))?;
        let mut v = vec![];
        for i in 0..self.0.planes().max(1) {
            let (p, len, bpr) = m.plane(i)?;
            // SAFETY: each slice covers exactly one plane while the buffer is locked, planes do not overlap, and &mut self is the only way to the
            // contents before `freeze`.
            v.push((unsafe { std::slice::from_raw_parts_mut(p, len) }, bpr));
        }
        Ok(f(&mut v))
    }
    /// Zero-copy Metal texture of a plane, to be written by GPU commands.
    pub fn texture(&self, plane: usize, f: Fmt) -> Result<Tex> {
        gpu().tex_cache.wrap(&self.0, plane, f, Some(&self.1))
    }
    /// The finished picture: waits until the GPU has run all commands that use its textures. They must have been committed.
    pub fn freeze(self) -> PixelBuffer {
        self.1.settle(true);
        self.0
    }
}
/// {IOSurfaceProperties:{}, MetalCompatibility:true}
pub fn metal_attributes() -> CFRetained<CFDictionary<CFString, CFType>> {
    let empty = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: constant CFString keys exported by CoreVideo.
    let (k1, k2) = unsafe { (kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey) };
    CFDictionary::from_slices(&[k1, k2], &[empty.as_ref() as &CFType, CFBoolean::new(true).as_ref()])
}
/// Attributes requesting a pixel format (and optional size) for decoder output pools.
pub fn pixel_attributes(format: u32, size: Option<(u32, u32)>) -> CFRetained<CFDictionary<CFString, CFType>> {
    let empty = CFDictionary::<CFString, CFType>::empty();
    let f = CFNumber::new_i32(format as i32);
    // SAFETY: constant CFString keys exported by CoreVideo.
    let (k1, k2, k3, k4, k5) = unsafe {
        (
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferWidthKey,
            kCVPixelBufferHeightKey,
        )
    };
    let (e, b, f): (&CFType, &CFType, &CFType) = (empty.as_ref(), CFBoolean::new(true).as_ref(), f.as_ref());
    match size {
        None => CFDictionary::from_slices(&[k1, k2, k3], &[e, b, f]),
        Some((w, h)) => {
            let (w, h) = (CFNumber::new_i32(w as i32), CFNumber::new_i32(h as i32));
            CFDictionary::from_slices(&[k1, k2, k3, k4, k5], &[e, b, f, w.as_ref(), h.as_ref()])
        }
    }
}

pub(crate) struct TexCache(CFRetained<CVMetalTextureCache>);
// SAFETY: CVMetalTextureCache is documented thread-safe.
unsafe impl Send for TexCache {}
unsafe impl Sync for TexCache {}
/// When a mapping was released last, as long as the cache may hold its surface. Looking through the cache gives back what was not used for a second and nothing younger
/// (its age by default; measured: at 0.90 s nothing, at 1.05 s all of it), so it is looked through until the last one is old enough.
static STALE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
const OLD: std::time::Duration = std::time::Duration::from_millis(1500);
struct CvTex(Option<(CFRetained<CVMetalTexture>, PixelBuffer)>);
// SAFETY: only held to keep the mapping alive; never touched again until release.
unsafe impl Send for CvTex {}
unsafe impl Sync for CvTex {}
impl Drop for CvTex {
    fn drop(&mut self) {
        // (first it is let go of, then it is told)
        drop(self.0.take());
        *STALE.lock() = Some(std::time::Instant::now());
        tidy::poke();
    }
}
impl TexCache {
    pub(crate) fn new(d: &Device) -> Result<TexCache> {
        let mut out: *mut CVMetalTextureCache = std::ptr::null_mut();
        // SAFETY: valid out pointer.
        let r = unsafe { CVMetalTextureCache::create(None, None, d, None, NonNull::from(&mut out)) };
        ensure!(r == 0, "CVMetalTextureCacheCreate failed ({r})");
        // SAFETY: create rule.
        Ok(TexCache(unsafe { CFRetained::from_raw(NonNull::new(out).context("texture cache")?) }))
    }
    fn wrap(&self, pb: &PixelBuffer, plane: usize, f: Fmt, writers: Option<&Arc<Writers>>) -> Result<Tex> {
        let (w, h) = pb.plane_size(plane);
        let mut out: *mut CVMetalTexture = std::ptr::null_mut();
        // SAFETY: pb is a live IOSurface-backed buffer; plane/size come from CoreVideo itself.
        let r = unsafe {
            CVMetalTextureCache::create_texture_from_image(
                None,
                &self.0,
                pb.cf(),
                None,
                f,
                w as usize,
                h as usize,
                plane,
                NonNull::from(&mut out),
            )
        };
        ensure!(r == 0 && !out.is_null(), "cannot map '{}' plane {plane} as {:?} ({r})", fourcc_str(pb.format()), f);
        // SAFETY: create rule.
        let cv = unsafe { CFRetained::from_raw(NonNull::new_unchecked(out)) };
        let t = CVMetalTextureGetTexture(&cv).context("no Metal texture")?;
        Ok(Tex::external(t, writers.is_some(), writers.cloned(), Some(Box::new(CvTex(Some((cv, pb.clone())))))))
    }
    /// Let go of the surfaces behind textures that are no longer used. The cache does this by itself only while it is being used, so without it
    /// the last pictures of every decoder would stay allocated.
    pub(crate) fn flush(&self) {
        {
            let mut g = STALE.lock();
            let Some(t) = *g else { return };
            // (before it is looked through: what is let go of from here on is not found by this one)
            if t.elapsed() >= OLD {
                *g = None
            }
        }
        self.0.flush(0)
    }
    /// It is to be looked through again.
    pub(crate) fn stale(&self) -> bool {
        STALE.lock().is_some()
    }
}
