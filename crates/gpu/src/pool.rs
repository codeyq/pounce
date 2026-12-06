//! Pooled textures and buffers. Idle ones are reused, bounded by a byte cap and given back to the system by `tidy`.
use crate::*;
use parking_lot::RwLock;
use std::any::Any;
use std::ptr::NonNull;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// Largest side of a 2D texture on every GPU Pounce runs on.
pub const MAX_SIDE: u32 = 16384;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TexDesc {
    pub w: u32,
    pub h: u32,
    pub fmt: Fmt,
    pub mips: bool,
    /// CPU readable/writable.
    pub shared: bool,
    /// Tile-memory only render target (never stored).
    pub memoryless: bool,
    /// Passes draw into it, no kernel writes it (they read it): then the GPU keeps it compressed, without loss. What kernels may write it keeps as it is.
    pub drawn: bool,
}
impl Default for TexDesc {
    fn default() -> Self {
        TexDesc { w: 1, h: 1, fmt: Fmt::RGBA16Float, mips: false, shared: false, memoryless: false, drawn: false }
    }
}

type RawTex = Retained<ProtocolObject<dyn MTLTexture>>;
type RawBuf = Retained<ProtocolObject<dyn MTLBuffer>>;
/// Why a resource could not be made. Command buffers that use one are not run; their `Fence` reports this.
pub(crate) type Failure = Option<Arc<str>>;
pub(crate) struct TexInner {
    t: RawTex,
    desc: TexDesc,
    home: Weak<Pool>,
    /// When it was made (`lost::lives`): what is older than the GPU as it is now is not used again.
    life: u32,
    /// GPU commands may write it.
    pub(crate) writable: bool,
    pub(crate) failed: Failure,
    /// A plane of a picture under construction.
    pub(crate) writers: Option<Arc<Writers>>,
    _keep: Option<Box<dyn Any + Send + Sync>>,
    /// What lies below black and above white in the picture in it is meant to be there.
    beyond: AtomicBool,
}
// SAFETY: MTLTexture/MTLBuffer are thread-safe objects (Metal documents resource creation/use from any thread); CPU access to contents is
// only exposed through &self methods that copy, and GPU/CPU races are excluded by the pool discipline documented in lib.rs.
unsafe impl Send for TexInner {}
unsafe impl Sync for TexInner {}
/// Cheaply clonable texture handle. Returns to its pool when the last clone drops.
#[derive(Clone)]
pub struct Tex(pub(crate) Arc<TexInner>);
impl Drop for TexInner {
    fn drop(&mut self) {
        if self.failed.is_none()
            && self.life == lost::lives()
            && let Some(p) = self.home.upgrade()
        {
            p.put_tex(self.desc, self.t.clone())
        }
    }
}
impl Tex {
    pub fn width(&self) -> u32 {
        self.0.desc.w
    }
    pub fn height(&self) -> u32 {
        self.0.desc.h
    }
    pub fn format(&self) -> Fmt {
        self.0.desc.fmt
    }
    /// Kernels may write into it.
    pub fn writable(&self) -> bool {
        self.0.writable && !self.0.desc.memoryless && !self.0.desc.drawn
    }
    /// Bytes of memory behind it, with what the GPU keeps of how they are compressed.
    pub fn allocated(&self) -> u64 {
        MTLResource::allocatedSize(&*self.0.t) as u64
    }
    pub fn ptr_eq(&self, o: &Tex) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
    pub fn id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
    /// Why this texture has no memory behind it (too large, out of memory). Commands that use it fail with the same words.
    pub fn failure(&self) -> Option<&str> {
        self.0.failed.as_deref()
    }
    /// Says whether what lies below black and above white in the picture that is drawn into it is meant to be there.
    pub fn set_beyond(&self, on: bool) {
        self.0.beyond.store(on, Ordering::Relaxed)
    }
    /// What lies beyond black and white is meant: whoever writes the picture keeps it.
    pub fn beyond(&self) -> bool {
        self.0.beyond.load(Ordering::Relaxed)
    }
    pub(crate) fn raw(&self) -> &ProtocolObject<dyn MTLTexture> {
        &self.0.t
    }
    pub(crate) fn external(t: RawTex, writable: bool, writers: Option<Arc<Writers>>, keep: Option<Box<dyn Any + Send + Sync>>) -> Tex {
        let desc = TexDesc { w: t.width() as u32, h: t.height() as u32, fmt: t.pixelFormat(), shared: t.storageMode() == MTLStorageMode::Shared, ..Default::default() };
        Tex(Arc::new(TexInner { t, desc, home: Weak::new(), life: 0, writable, failed: None, writers, _keep: keep, beyond: AtomicBool::new(false) }))
    }
    /// Shared textures only.
    pub fn upload(&self, x: u32, y: u32, w: u32, h: u32, data: &[u8]) {
        let bpr = w as usize * bytes_per_pixel(self.format());
        let fits = |at: u32, n: u32, size: u32| at.checked_add(n).is_some_and(|e| e <= size);
        let inside = fits(x, w, self.width()) && fits(y, h, self.height()) && data.len() >= bpr * h as usize;
        assert!(inside, "texture upload out of range");
        assert!(self.0.desc.shared, "upload into a texture the CPU cannot write");
        if w == 0 || h == 0 || self.0.failed.is_some() {
            return;
        }
        let r = region([x, y, 0], [w, h, 1]);
        // SAFETY: shared storage, region and data length validated above.
        unsafe { self.0.t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(r, 0, NonNull::new(data.as_ptr() as *mut _).unwrap(), bpr) }
    }
    /// Shared textures only; the GPU must be done writing (wait on the Cmd).
    pub fn read(&self) -> Vec<u8> {
        assert!(self.0.desc.shared, "read of a texture the CPU cannot read");
        let (w, h) = (self.width(), self.height());
        let bpr = w as usize * bytes_per_pixel(self.format());
        let mut v = vec![0u8; bpr * h as usize];
        if self.0.failed.is_none() {
            // SAFETY: shared storage; v holds exactly bpr*h bytes.
            unsafe {
                let p = NonNull::new(v.as_mut_ptr() as *mut _).unwrap();
                self.0.t.getBytes_bytesPerRow_fromRegion_mipmapLevel(p, bpr, region([0; 3], [w, h, 1]), 0)
            };
        }
        v
    }
}
fn region(o: [u32; 3], s: [u32; 3]) -> MTLRegion {
    MTLRegion {
        origin: MTLOrigin { x: o[0] as usize, y: o[1] as usize, z: o[2] as usize },
        size: MTLSize { width: s[0] as usize, height: s[1] as usize, depth: s[2] as usize },
    }
}

pub(crate) struct BufInner {
    b: RawBuf,
    pub(crate) cap: usize,
    home: Weak<Pool>,
    life: u32,
    pub(crate) failed: Failure,
    /// CPU copies in and out of different clones must not overlap.
    cpu: RwLock<()>,
}
// SAFETY: see TexInner; CPU copies are serialized by `cpu`.
unsafe impl Send for BufInner {}
unsafe impl Sync for BufInner {}
impl Drop for BufInner {
    fn drop(&mut self) {
        if self.failed.is_none()
            && self.life == lost::lives()
            && let Some(p) = self.home.upgrade()
        {
            p.put_buf(self.cap, self.b.clone())
        }
    }
}
/// CPU-visible buffer. Clones share the memory; CPU access from several threads is ordered by a lock, access by the GPU by waiting on the Cmd.
#[derive(Clone)]
pub struct Buf {
    pub(crate) i: Arc<BufInner>,
    len: usize,
}
impl Buf {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn failure(&self) -> Option<&str> {
        self.i.failed.as_deref()
    }
    pub(crate) fn raw(&self) -> &ProtocolObject<dyn MTLBuffer> {
        &self.i.b
    }
    fn bytes(&self) -> *mut u8 {
        self.i.b.contents().as_ptr() as *mut u8
    }
    pub fn write<T: bytemuck::Pod>(&self, byte_off: usize, data: &[T]) {
        let b: &[u8] = bytemuck::cast_slice(data);
        assert!(byte_off.checked_add(b.len()).is_some_and(|e| e <= self.len), "buffer write out of range");
        if self.i.failed.is_some() {
            return;
        }
        let _cpu = self.i.cpu.write();
        // SAFETY: bounds checked; shared storage; no other CPU copy runs while the lock is held.
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), self.bytes().add(byte_off), b.len()) }
    }
    /// GPU must be done writing.
    pub fn read<T: bytemuck::Pod>(&self, byte_off: usize, count: usize) -> Vec<T> {
        let n = count.checked_mul(std::mem::size_of::<T>()).expect("buffer read out of range");
        assert!(byte_off.checked_add(n).is_some_and(|e| e <= self.len), "buffer read out of range");
        if self.i.failed.is_some() {
            return vec![T::zeroed(); count];
        }
        let mut v: Vec<T> = Vec::with_capacity(count);
        let _cpu = self.i.cpu.read();
        // SAFETY: bounds checked; no CPU write runs while the lock is held; `count` values of T: Pod (any bytes are valid) are initialized.
        unsafe {
            std::ptr::copy_nonoverlapping(self.bytes().add(byte_off), v.as_mut_ptr() as *mut u8, n);
            v.set_len(count);
        }
        v
    }
    /// The same without a copy, for what is large and read once: what is in the buffer while `f` runs. GPU must be done writing.
    pub fn view<T: bytemuck::Pod, R>(&self, byte_off: usize, count: usize, f: impl FnOnce(&[T]) -> R) -> R {
        let n = count.checked_mul(std::mem::size_of::<T>()).expect("buffer read out of range");
        assert!(byte_off.checked_add(n).is_some_and(|e| e <= self.len), "buffer read out of range");
        assert!(byte_off.is_multiple_of(std::mem::align_of::<T>()), "buffer read at an odd place");
        if self.i.failed.is_some() {
            return f(&vec![T::zeroed(); count]);
        }
        let _cpu = self.i.cpu.read();
        // SAFETY: bounds and alignment checked (shared buffers begin on a page); no CPU write runs while the lock is held; any bytes are a T: Pod.
        f(unsafe { std::slice::from_raw_parts(self.bytes().add(byte_off) as *const T, count) })
    }
    pub fn fill_zero(&self) {
        if self.i.failed.is_some() {
            return;
        }
        let _cpu = self.i.cpu.write();
        // SAFETY: the whole buffer, exclusively.
        unsafe { std::ptr::write_bytes(self.bytes(), 0, self.len) }
    }
}

struct Idle<T> {
    v: T,
    bytes: u64,
    since: Instant,
}
#[derive(Default)]
struct Store {
    tex: HashMap<TexDesc, Vec<Idle<RawTex>>>,
    buf: HashMap<usize, Vec<Idle<RawBuf>>>,
    bytes: u64,
}
/// Resources on their way out: dropped after the lock is released, freeing memory takes long.
#[derive(Default)]
struct Gone(Vec<RawTex>, Vec<RawBuf>);
impl Store {
    /// Remove idle resources, longest unused first, until at most `cap` bytes are left.
    fn shrink(&mut self, cap: u64) -> Gone {
        let mut g = Gone::default();
        while self.bytes > cap {
            // the front of every list is its oldest entry
            let t = self.tex.iter().filter_map(|(k, v)| Some((v.first()?.since, *k))).min_by_key(|x| x.0);
            let b = self.buf.iter().filter_map(|(k, v)| Some((v.first()?.since, *k))).min_by_key(|x| x.0);
            match (t, b) {
                (Some(t), b) if b.is_none_or(|b| t.0 <= b.0) => {
                    let i = self.tex.get_mut(&t.1).expect("listed").remove(0);
                    self.bytes -= i.bytes;
                    g.0.push(i.v)
                }
                (_, Some(b)) => {
                    let i = self.buf.get_mut(&b.1).expect("listed").remove(0);
                    self.bytes -= i.bytes;
                    g.1.push(i.v)
                }
                _ => break,
            }
        }
        g
    }
    fn expire(&mut self, idle: f32) -> Gone {
        fn take<K, T>(m: &mut HashMap<K, Vec<Idle<T>>>, idle: f32, bytes: &mut u64, out: &mut Vec<T>) {
            m.retain(|_, v| {
                let n = v.iter().take_while(|i| i.since.elapsed().as_secs_f32() >= idle).count();
                for i in v.drain(..n) {
                    *bytes -= i.bytes;
                    out.push(i.v)
                }
                !v.is_empty()
            })
        }
        let mut g = Gone::default();
        take(&mut self.tex, idle, &mut self.bytes, &mut g.0);
        take(&mut self.buf, idle, &mut self.bytes, &mut g.1);
        g
    }
}
pub struct Pool {
    dev: Device,
    store: Mutex<Store>,
    cap: AtomicU64,
    refuse: AtomicBool,
    /// What failed resources bind instead of memory.
    none: (RawTex, RawBuf),
}
// SAFETY: raw Metal resources are thread-safe, see TexInner; all access is under mutexes.
unsafe impl Send for Pool {}
unsafe impl Sync for Pool {}
impl Pool {
    pub(crate) fn new(dev: Device, cap: u64) -> Result<Pool> {
        let t = make_tex(&dev, &TexDesc::default()).context("texture")?;
        let b = dev.newBufferWithLength_options(256, MTLResourceOptions::StorageModeShared).context("buffer")?;
        Ok(Pool { dev, store: Mutex::default(), cap: AtomicU64::new(cap), refuse: AtomicBool::new(false), none: (t, b) })
    }
    /// Allocate; when there is no memory give idle resources back and try again; the failure is kept in the resource (E-10: no panic).
    fn make<T>(&self, what: impl Fn() -> String, f: impl Fn() -> Option<T>) -> std::result::Result<T, Arc<str>> {
        let go = || if self.refuse.load(Ordering::Relaxed) { None } else { f() };
        let there = |t: T| {
            if SHORT.load(Ordering::Relaxed) {
                short(false)
            }
            t
        };
        if let Some(t) = go() {
            return Ok(there(t));
        }
        self.trim(0.0);
        go().map(there).ok_or_else(|| {
            let e = format!("out of GPU memory for {}", what());
            loge!("gpu", "{e}");
            short(true);
            e.into()
        })
    }
    pub(crate) fn texture(this: &Arc<Pool>, d: &TexDesc) -> Tex {
        let d = TexDesc { w: d.w.max(1), h: d.h.max(1), ..*d };
        let made = match this.take_tex(&d) {
            Some(t) => Ok(t),
            None if d.w.max(d.h) > MAX_SIDE => {
                let e = format!("a picture of {}x{} is larger than the {MAX_SIDE} pixels per side the GPU supports", d.w, d.h);
                loge!("gpu", "{e}");
                Err(e.into())
            }
            None => this.make(|| format!("a {}x{} {:?} texture", d.w, d.h, d.fmt), || make_tex(&this.dev, &d)),
        };
        let (t, failed) = match made {
            Ok(t) => (t, None),
            Err(e) => (this.none.0.clone(), Some(e)),
        };
        Tex(Arc::new(TexInner {
            t,
            desc: d,
            home: Arc::downgrade(this),
            life: lost::lives(),
            writable: true,
            failed,
            writers: None,
            _keep: None,
            beyond: AtomicBool::new(false),
        }))
    }
    fn take_tex(&self, d: &TexDesc) -> Option<RawTex> {
        let mut s = self.store.lock();
        let i = s.tex.get_mut(d)?.pop()?;
        s.bytes -= i.bytes;
        Some(i.v)
    }
    /// Read-only 3D texture of RGBA32F texels, x fastest.
    pub(crate) fn texture3d(this: &Arc<Pool>, size: [u32; 3], rgba: &[[f32; 4]]) -> Tex {
        let [w, h, n] = size.map(|v| v.clamp(1, 2048));
        assert_eq!(rgba.len(), (w * h * n) as usize, "3D texture size mismatch");
        let td = MTLTextureDescriptor::new();
        td.setTextureType(MTLTextureType::Type3D);
        td.setPixelFormat(Fmt::RGBA32Float);
        // SAFETY: sizes within Metal limits (≤ 2048).
        unsafe {
            td.setWidth(w as usize);
            td.setHeight(h as usize);
            td.setDepth(n as usize)
        };
        td.setUsage(MTLTextureUsage::ShaderRead);
        td.setStorageMode(MTLStorageMode::Shared);
        let desc = TexDesc { w, h, fmt: Fmt::RGBA32Float, ..Default::default() };
        let (t, failed) = match this.make(|| format!("a {w}x{h}x{n} LUT"), || this.dev.newTextureWithDescriptor(&td)) {
            Ok(t) => (t, None),
            Err(e) => (this.none.0.clone(), Some(e)),
        };
        if failed.is_none() {
            let (bpr, p) = (w as usize * 16, NonNull::new(rgba.as_ptr() as *mut _).expect("data"));
            // SAFETY: rgba holds w*h*n RGBA32F texels.
            unsafe {
                t.replaceRegion_mipmapLevel_slice_withBytes_bytesPerRow_bytesPerImage(
                    region([0; 3], [w, h, n]),
                    0,
                    0,
                    p,
                    bpr,
                    bpr * h as usize,
                )
            };
        }
        Tex(Arc::new(TexInner {
            t,
            desc,
            home: Weak::new(),
            life: 0,
            writable: false,
            failed,
            writers: None,
            _keep: None,
            beyond: AtomicBool::new(false),
        }))
    }
    pub(crate) fn buffer(this: &Arc<Pool>, len: usize) -> Buf {
        let cap = len.max(256).next_power_of_two();
        let idle = {
            let mut s = this.store.lock();
            let i = s.buf.get_mut(&cap).and_then(|v| v.pop());
            s.bytes -= i.as_ref().map_or(0, |i| i.bytes);
            i.map(|i| i.v)
        };
        let made = match idle {
            Some(b) => Ok(b),
            None => this.make(
                || format!("a {cap} byte buffer"),
                || {
                    let fits = cap <= this.dev.maxBufferLength();
                    fits.then(|| this.dev.newBufferWithLength_options(cap, MTLResourceOptions::StorageModeShared)).flatten()
                },
            ),
        };
        let (b, failed) = match made {
            Ok(b) => (b, None),
            Err(e) => (this.none.1.clone(), Some(e)),
        };
        Buf { i: Arc::new(BufInner { b, cap, home: Arc::downgrade(this), life: lost::lives(), failed, cpu: RwLock::new(()) }), len }
    }
    fn put_tex(&self, d: TexDesc, v: RawTex) {
        let bytes = MTLResource::allocatedSize(&*v) as u64;
        let gone = {
            let mut s = self.store.lock();
            s.tex.entry(d).or_default().push(Idle { v, bytes, since: Instant::now() });
            s.bytes += bytes;
            s.shrink(self.cap.load(Ordering::Relaxed))
        };
        drop(gone);
        tidy::poke();
    }
    fn put_buf(&self, c: usize, v: RawBuf) {
        let gone = {
            let mut s = self.store.lock();
            s.buf.entry(c).or_default().push(Idle { v, bytes: c as u64, since: Instant::now() });
            s.bytes += c as u64;
            s.shrink(self.cap.load(Ordering::Relaxed))
        };
        drop(gone);
        tidy::poke();
    }
    pub(crate) fn trim(&self, idle: f32) {
        let gone = self.store.lock().expire(idle);
        drop(gone);
    }
    pub(crate) fn bytes(&self) -> u64 {
        self.store.lock().bytes
    }
    /// Gives idle resources back until no more than so many bytes are left.
    pub(crate) fn shrink(&self, to: u64) {
        let gone = self.store.lock().shrink(to);
        drop(gone)
    }
    pub(crate) fn set_cap(&self, bytes: u64) {
        self.cap.store(bytes, Ordering::Relaxed);
        let gone = self.store.lock().shrink(bytes);
        drop(gone);
    }
    /// What is idle is not used again, nor what comes back.
    pub(crate) fn renew(&self) {
        self.trim(0.0)
    }
    pub(crate) fn set_refuse(&self, on: bool) {
        self.refuse.store(on, Ordering::Relaxed)
    }
}
/// The last thing that was asked for could not be made: there was no memory.
static SHORT: AtomicBool = AtomicBool::new(false);
type Told = Box<dyn Fn(bool) -> bool + Send>;
static TOLD: Mutex<Vec<Told>> = Mutex::new(vec![]);
/// `f` is told when there is no memory of the GPU for what is asked for, and when there is again, on a thread of its own, until it answers no.
pub fn on_short(f: impl Fn(bool) -> bool + Send + 'static) {
    TOLD.lock().push(Box::new(f))
}
#[cold]
fn short(on: bool) {
    if SHORT.swap(on, Ordering::AcqRel) != on {
        sys::spawn("gpu.short", sys::Qos::UserInitiated, || {
            // (one after the other, as it is then: none is lost, and the last one is right)
            static SAID: Mutex<bool> = Mutex::new(false);
            let mut said = SAID.lock();
            let on = SHORT.load(Ordering::Acquire);
            if std::mem::replace(&mut *said, on) == on {
                return;
            }
            let mut l = std::mem::take(&mut *TOLD.lock());
            l.retain(|f| f(on));
            TOLD.lock().extend(l)
        });
    }
}
fn make_tex(dev: &Device, d: &TexDesc) -> Option<RawTex> {
    // SAFETY: plain descriptor construction with positive size.
    let td = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(d.fmt, d.w as usize, d.h as usize, d.mips)
    };
    if d.memoryless {
        td.setUsage(MTLTextureUsage::RenderTarget);
        td.setStorageMode(MTLStorageMode::Memoryless)
    } else {
        let kernels = if d.drawn { MTLTextureUsage::empty() } else { MTLTextureUsage::ShaderWrite };
        td.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead | kernels);
        td.setStorageMode(if d.shared { MTLStorageMode::Shared } else { MTLStorageMode::Private });
    }
    dev.newTextureWithDescriptor(&td)
}
