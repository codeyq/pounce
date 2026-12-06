//! Safe wrapper over Metal. All Metal `unsafe` in Pounce lives in this crate.
//!
//! * `gpu()` — process-wide context. `gpu().main` is the interactive queue (viewer, UI, playback); `gpu().background` is for export,
//!   thumbnails and analysis. Textures and buffers come from per-queue pools and return to them on drop; automatic hazard tracking
//!   makes reuse safe as long as a pooled texture is only used on the queue it came from (or after its commands completed). Pools are
//!   bounded and shrink by themselves (`tidy`). A resource that could not be allocated exists but fails the commands that use it.
//! * `Cmd` — one command buffer. It owns transient constant data and keeps resources alive until the GPU is done.
//! * `lost` — a GPU that gives up: everything on it is made anew.
//! * `apart` — what a stranger has written is compiled in a process of its own first, in so much time and memory.
//! * Shaders are compiled at run time from source (no offline toolchain): `register_source` + `library`, or `compile` for JIT code.
pub mod apart;
mod cmd;
pub mod count;
mod display;
mod line;
pub mod lost;
mod once;
mod pixbuf;
mod pool;
mod share;
mod surface;
mod tidy;

pub use cmd::*;
pub use display::{DisplayCodes, profile_of};
pub use lost::Kept;
pub use pixbuf::*;
pub use pool::*;
pub use share::Shared;
pub use surface::*;
pub use tidy::IDLE;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use parking_lot::{Mutex, RwLock};
use pn_base::*;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub use objc2_metal::MTLPixelFormat as Fmt;
pub type Device = Retained<ProtocolObject<dyn MTLDevice>>;

/// Formats used across the app.
pub mod fmt {
    use super::Fmt;
    pub const RGBA16F: Fmt = Fmt::RGBA16Float;
    pub const RGBA32F: Fmt = Fmt::RGBA32Float;
    pub const BGR10A2: Fmt = Fmt::BGR10A2Unorm;
    pub const RGB10A2: Fmt = Fmt::RGB10A2Unorm;
    pub const BGRA8: Fmt = Fmt::BGRA8Unorm;
    pub const RGBA8: Fmt = Fmt::RGBA8Unorm;
    pub const R8: Fmt = Fmt::R8Unorm;
    pub const RG8: Fmt = Fmt::RG8Unorm;
    pub const R16: Fmt = Fmt::R16Unorm;
    pub const RG16: Fmt = Fmt::RG16Unorm;
    pub const R16F: Fmt = Fmt::R16Float;
    pub const R32F: Fmt = Fmt::R32Float;
    pub const RGBA16: Fmt = Fmt::RGBA16Unorm;
}
pub fn bytes_per_pixel(f: Fmt) -> usize {
    match f {
        Fmt::R8Unorm => 1,
        Fmt::RG8Unorm | Fmt::R16Unorm | Fmt::R16Float => 2,
        Fmt::RGBA16Float | Fmt::RGBA16Unorm | Fmt::RG32Float => 8,
        Fmt::RGBA32Float => 16,
        _ => 4,
    }
}

pub struct Gpu {
    pub device: Device,
    pub main: Queue,
    pub background: Queue,
    sources: Mutex<HashMap<&'static str, Vec<&'static str>>>,
    libs: Mutex<HashMap<u64, Lib>>,
    /// Pipelines, with what they were made of.
    render_psos: Mutex<HashMap<u64, (RenderPso, Drawing)>>,
    compute_psos: Mutex<HashMap<u64, (ComputePso, Kernel)>>,
    /// Libraries, pipelines and kernels that some thread makes right now.
    making: [once::Once; 3],
    samplers: [Retained<ProtocolObject<dyn MTLSamplerState>>; 3],
    pub(crate) tex_cache: pixbuf::TexCache,
}
/// Samplers bound by index.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Samp {
    Linear = 0,
    Nearest = 1,
    LinearRepeat = 2,
}

#[derive(Clone)]
pub struct Lib {
    inner: Retained<ProtocolObject<dyn MTLLibrary>>,
    hash: u64,
}
#[derive(Clone)]
pub struct RenderPso(pub(crate) Retained<ProtocolObject<dyn MTLRenderPipelineState>>);
#[derive(Clone)]
pub struct ComputePso {
    pub(crate) inner: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    /// Texture slots the kernel writes, one bit each.
    pub(crate) writes: u128,
    pub tew: usize,
    pub max: usize,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Blend {
    #[default]
    None,
    Premul,
    Alpha,
    Add,
    /// Light is added, coverages lie over one another.
    Light,
}
/// What a pipeline is made of.
#[derive(Clone)]
struct Drawing {
    lib: Lib,
    vs: String,
    fs: String,
    color: Vec<Fmt>,
    blend: Blend,
    constants: Vec<(u32, Const)>,
}
#[derive(Clone)]
struct Kernel {
    lib: Lib,
    name: String,
    constants: Vec<(u32, Const)>,
}
pub struct PipelineDesc<'a> {
    pub vs: &'a str,
    pub fs: &'a str,
    pub color: &'a [Fmt],
    pub blend: Blend,
    pub constants: &'a [(u32, Const)],
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Const {
    Bool(bool),
    Int(i32),
    Uint(u32),
    Float(f32),
}
impl Const {
    fn bits(self) -> u64 {
        match self {
            Const::Bool(b) => b as u64,
            Const::Int(i) => i as u32 as u64 | 1 << 40,
            Const::Uint(u) => u as u64 | 2 << 40,
            Const::Float(f) => f.to_bits() as u64 | 3 << 40,
        }
    }
}

const MAIN: (&str, usize) = ("pounce.main", 0);
const BACKGROUND: (&str, usize) = ("pounce.background", 1);
pub fn gpu() -> &'static Gpu {
    static G: OnceLock<Gpu> = OnceLock::new();
    G.get_or_init(|| Gpu::new().expect("Metal device"))
}
pub fn available() -> bool {
    MTLCreateSystemDefaultDevice().is_some()
}

impl Gpu {
    fn new() -> Result<Gpu> {
        let device = MTLCreateSystemDefaultDevice().context("no Metal device")?;
        let sampler = |linear: bool, repeat: bool| {
            let d = MTLSamplerDescriptor::new();
            let f = if linear { MTLSamplerMinMagFilter::Linear } else { MTLSamplerMinMagFilter::Nearest };
            d.setMinFilter(f);
            d.setMagFilter(f);
            d.setMipFilter(if linear { MTLSamplerMipFilter::Linear } else { MTLSamplerMipFilter::NotMipmapped });
            let a = if repeat { MTLSamplerAddressMode::Repeat } else { MTLSamplerAddressMode::ClampToEdge };
            d.setSAddressMode(a);
            d.setTAddressMode(a);
            d.setRAddressMode(MTLSamplerAddressMode::ClampToEdge);
            device.newSamplerStateWithDescriptor(&d).context("sampler")
        };
        // idle resources may keep a quarter of the memory meant for the GPU busy, less for jobs
        let memory = device.recommendedMaxWorkingSetSize();
        Ok(Gpu {
            main: Queue::new(&device, MAIN, memory / 4)?,
            background: Queue::new(&device, BACKGROUND, memory / 8)?,
            sources: Mutex::default(),
            libs: Mutex::default(),
            render_psos: Mutex::default(),
            compute_psos: Mutex::default(),
            making: Default::default(),
            samplers: [sampler(true, false)?, sampler(false, false)?, sampler(true, true)?],
            tex_cache: pixbuf::TexCache::new(&device)?,
            device,
        })
    }
    pub fn name(&self) -> String {
        self.device.name().to_string()
    }
    pub fn recommended_memory(&self) -> u64 {
        self.device.recommendedMaxWorkingSetSize()
    }
    pub fn allocated(&self) -> u64 {
        self.device.currentAllocatedSize() as u64
    }
    /// Free pooled resources unused for this long (seconds) and surfaces that are no longer mapped. Happens by itself every second; 0 under
    /// memory pressure. Returns whether there will be something to look at again.
    pub fn trim(&self, idle: f32) -> bool {
        self.tex_cache.flush();
        self.main.pool.trim(idle);
        self.background.pool.trim(idle);
        self.main.pool_bytes() + self.background.pool_bytes() > 0 || self.tex_cache.stale()
    }
    /// Pictures of decoders that nobody needs any more are given back now. (Otherwise within a second.)
    pub fn flush_surfaces(&self) {
        self.tex_cache.flush()
    }
    pub(crate) fn sampler(&self, s: Samp) -> &ProtocolObject<dyn MTLSamplerState> {
        &self.samplers[s as usize]
    }

    /// Register named shader source parts; later `library(name)` compiles their concatenation (cached).
    pub fn register_source(&self, name: &'static str, parts: &[&'static str]) {
        self.sources.lock().entry(name).or_insert_with(|| parts.to_vec());
    }
    pub fn source(&self, name: &str) -> Result<String> {
        Ok(self.sources.lock().get(name).with_context(|| format!("no shader source '{name}'"))?.join("\n"))
    }
    pub fn library(&self, name: &str) -> Result<Lib> {
        let s = self.source(name)?;
        self.compile(name, &s)
    }
    /// Compile MSL at run time; identical source is compiled once per process (the OS also caches across launches).
    pub fn compile(&self, label: &str, src: &str) -> Result<Lib> {
        let hash = hash64(src.as_bytes(), 0);
        self.making[0].get(hash, || self.libs.lock().get(&hash).cloned(), || making(label), || self.compile_now(label, src, hash))
    }
    fn compile_now(&self, label: &str, src: &str, hash: u64) -> Result<Lib> {
        let _p = perf::scope("gpu.compile_library");
        let o = MTLCompileOptions::new();
        #[allow(deprecated)]
        o.setFastMathEnabled(true);
        let made =
            sys::at_least(sys::Qos::UserInitiated, || self.device.newLibraryWithSource_options_error(&NSString::from_str(src), Some(&o)));
        let l = made.map_err(|e| {
            let msg = e.localizedDescription().to_string();
            anyhow!("shader '{label}' failed to compile:\n{}", annotate(src, &msg))
        })?;
        l.setLabel(Some(&NSString::from_str(label)));
        let l = Lib { inner: l, hash };
        self.libs.lock().insert(hash, l.clone());
        Ok(l)
    }
    fn function(&self, lib: &Lib, name: &str, consts: &[(u32, Const)]) -> Result<Retained<ProtocolObject<dyn MTLFunction>>> {
        let n = NSString::from_str(name);
        if consts.is_empty() {
            return lib.inner.newFunctionWithName(&n).with_context(|| format!("no shader function '{name}'"));
        }
        let cv = MTLFunctionConstantValues::new();
        for &(i, c) in consts {
            let (p, ty): ([u8; 4], MTLDataType) = match c {
                Const::Bool(b) => ([b as u8, 0, 0, 0], MTLDataType::Bool),
                Const::Int(v) => (v.to_ne_bytes(), MTLDataType::Int),
                Const::Uint(v) => (v.to_ne_bytes(), MTLDataType::UInt),
                Const::Float(v) => (v.to_ne_bytes(), MTLDataType::Float),
            };
            // SAFETY: p outlives the call and holds at least the size of the declared type.
            unsafe { cv.setConstantValue_type_atIndex(std::ptr::NonNull::from(&p).cast(), ty, i as usize) };
        }
        sys::at_least(sys::Qos::UserInitiated, || lib.inner.newFunctionWithName_constantValues_error(&n, &cv))
            .map_err(|e| anyhow!("shader function '{name}': {}", e.localizedDescription()))
    }
    pub fn render_pipeline(&self, lib: &Lib, d: &PipelineDesc) -> Result<RenderPso> {
        let mut h = hash64(d.vs.as_bytes(), lib.hash);
        h = hash64(d.fs.as_bytes(), h ^ 1);
        for f in d.color {
            h = hash64(&(f.0 as u64).to_le_bytes(), h)
        }
        h = hash64(&[d.blend as u8], h);
        for (i, c) in d.constants {
            h = hash64(&((*i as u64) << 48 ^ c.bits()).to_le_bytes(), h)
        }
        let make = || {
            let p = self.render_pipeline_now(lib, d)?;
            let of = Drawing { lib: lib.clone(), vs: d.vs.into(), fs: d.fs.into(), color: d.color.to_vec(), blend: d.blend, constants: d.constants.to_vec() };
            self.render_psos.lock().insert(h, (p.clone(), of));
            Ok(p)
        };
        self.making[1].get(h, || self.render_psos.lock().get(&h).map(|p| p.0.clone()), || making(d.fs), make)
    }
    fn render_pipeline_now(&self, lib: &Lib, d: &PipelineDesc) -> Result<RenderPso> {
        let _p = perf::scope("gpu.pipeline");
        let desc = MTLRenderPipelineDescriptor::new();
        desc.setLabel(Some(&NSString::from_str(d.fs)));
        desc.setVertexFunction(Some(&*self.function(lib, d.vs, &[])?));
        desc.setFragmentFunction(Some(&*self.function(lib, d.fs, d.constants)?));
        for (i, f) in d.color.iter().enumerate() {
            // SAFETY: at most 8 color attachments are ever declared.
            let a = unsafe { desc.colorAttachments().objectAtIndexedSubscript(i) };
            a.setPixelFormat(*f);
            if d.blend != Blend::None {
                a.setBlendingEnabled(true);
                let (src, dst) = match d.blend {
                    Blend::Premul => (MTLBlendFactor::One, MTLBlendFactor::OneMinusSourceAlpha),
                    Blend::Alpha => (MTLBlendFactor::SourceAlpha, MTLBlendFactor::OneMinusSourceAlpha),
                    _ => (MTLBlendFactor::One, MTLBlendFactor::One),
                };
                a.setSourceRGBBlendFactor(src);
                a.setDestinationRGBBlendFactor(dst);
                a.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                a.setDestinationAlphaBlendFactor(if d.blend == Blend::Add {
                    MTLBlendFactor::One
                } else {
                    MTLBlendFactor::OneMinusSourceAlpha
                });
            }
        }
        let p = sys::at_least(sys::Qos::UserInitiated, || self.device.newRenderPipelineStateWithDescriptor_error(&desc))
            .map_err(|e| anyhow!("pipeline {}/{}: {}", d.vs, d.fs, e.localizedDescription()))?;
        Ok(RenderPso(p))
    }
    pub fn compute_pipeline(&self, lib: &Lib, name: &str, consts: &[(u32, Const)]) -> Result<ComputePso> {
        let mut h = hash64(name.as_bytes(), lib.hash ^ 7);
        for (i, c) in consts {
            h = hash64(&((*i as u64) << 48 ^ c.bits()).to_le_bytes(), h)
        }
        let make = || {
            let p = self.compute_pipeline_now(lib, name, consts)?;
            self.compute_psos.lock().insert(h, (p.clone(), Kernel { lib: lib.clone(), name: name.into(), constants: consts.to_vec() }));
            Ok(p)
        };
        self.making[2].get(h, || self.compute_psos.lock().get(&h).map(|p| p.0.clone()), || making(name), make)
    }
    fn compute_pipeline_now(&self, lib: &Lib, name: &str, consts: &[(u32, Const)]) -> Result<ComputePso> {
        let _p = perf::scope("gpu.pipeline");
        let f = self.function(lib, name, consts)?;
        let mut info = None;
        // SAFETY: a kernel of this library; the reflection is only read below.
        let p = sys::at_least(sys::Qos::UserInitiated, || unsafe {
            self.device.newComputePipelineStateWithFunction_options_reflection_error(&f, MTLPipelineOption::BindingInfo, Some(&mut info))
        })
        .map_err(|e| anyhow!("compute {name}: {}", e.localizedDescription()))?;
        let writes = info.with_context(|| format!("compute {name}: no reflection"))?.bindings().iter().map(|b| written_slots(&b)).fold(0, |a, b| a | b);
        Ok(ComputePso { writes, tew: p.threadExecutionWidth(), max: p.maxTotalThreadsPerThreadgroup(), inner: p })
    }
    /// All of them once more, by whoever makes everything anew: no thread that draws waits for a compiler afterwards. One that cannot be made now is made by who needs
    /// it.
    fn renew_pipelines(&self) {
        let drawings: Vec<_> = self.render_psos.lock().iter().map(|(h, p)| (*h, p.1.clone())).collect();
        for (h, d) in drawings {
            let made = self.render_pipeline_now(&d.lib, &PipelineDesc { vs: &d.vs, fs: &d.fs, color: &d.color, blend: d.blend, constants: &d.constants });
            match made {
                Ok(p) => drop(self.render_psos.lock().insert(h, (p, d))),
                Err(_) => drop(self.render_psos.lock().remove(&h)),
            }
        }
        let kernels: Vec<_> = self.compute_psos.lock().iter().map(|(h, p)| (*h, p.1.clone())).collect();
        for (h, k) in kernels {
            match self.compute_pipeline_now(&k.lib, &k.name, &k.constants) {
                Ok(p) => drop(self.compute_psos.lock().insert(h, (p, k))),
                Err(_) => drop(self.compute_psos.lock().remove(&h)),
            }
        }
    }
}
thread_local! {
    static MADE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn making(what: &str) {
    MADE.with_borrow_mut(|m| m.push(what.into()))
}
/// How many libraries and pipelines the calling thread made so far, that is: waited for (tests: the first use of something makes none).
#[doc(hidden)]
pub fn made_here() -> u64 {
    MADE.with_borrow(|m| m.len() as u64)
}
/// The names of all but the first `from` of them.
#[doc(hidden)]
pub fn made_here_since(from: u64) -> Vec<String> {
    MADE.with_borrow(|m| m.get(from as usize..).unwrap_or(&[]).to_vec())
}
/// The texture slots of a binding that the shader writes.
fn written_slots(b: &ProtocolObject<dyn MTLBinding>) -> u128 {
    if b.r#type() != MTLBindingType::Texture || b.access() == MTLBindingAccess::ReadOnly || !b.isUsed() {
        return 0;
    }
    // SAFETY: bindings of this type are texture bindings; the length of an array of textures is a property of those.
    let n: usize = unsafe { objc2::msg_send![b, arrayLength] };
    (b.index()..b.index() + n.max(1)).filter(|i| *i < 128).fold(0, |m, i| m | 1 << i)
}
/// Attach the offending source lines to a Metal compiler message ("program_source:12:5: error: ...").
fn annotate(src: &str, msg: &str) -> String {
    let lines: Vec<&str> = src.lines().collect();
    let mut o = String::new();
    for l in msg.lines() {
        o.push_str(l);
        o.push('\n');
        if let Some(rest) = l.strip_prefix("program_source:") {
            if let Some(n) = rest.split(':').next().and_then(|n| n.parse::<usize>().ok()) {
                if let Some(s) = lines.get(n.wrapping_sub(1)) {
                    o.push_str("    > ");
                    o.push_str(s);
                    o.push('\n')
                }
            }
        }
    }
    o
}

/// One Metal command queue plus its resource pools.
/// Holds a queue back until it is dropped.
#[doc(hidden)]
pub struct Hold(Retained<ProtocolObject<dyn MTLSharedEvent>>);
impl Drop for Hold {
    fn drop(&mut self) {
        self.0.setSignaledValue(1)
    }
}
type RawQueue = Retained<ProtocolObject<dyn MTLCommandQueue>>;
pub struct Queue {
    /// The last one is it. Those from before stay: code of others may have been given one.
    q: RwLock<Vec<RawQueue>>,
    /// Which of both (`lost::ended`).
    pub(crate) no: usize,
    pub(crate) pool: Arc<Pool>,
    pub(crate) line: Arc<line::Line>,
}
impl Queue {
    fn new(d: &Device, (label, no): (&str, usize), cap: u64) -> Result<Queue> {
        Ok(Queue { q: RwLock::new(vec![raw_queue(d, label)?]), no, pool: Arc::new(Pool::new(d.clone(), cap)?), line: Arc::default() })
    }
    fn renew(&self, d: &Device, (label, _): (&str, usize)) -> Result<()> {
        let q = raw_queue(d, label)?;
        self.q.write().push(q);
        self.pool.renew();
        Ok(())
    }
    pub(crate) fn begin(&self) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        self.q.read().last()?.commandBuffer()
    }
    pub(crate) fn raw(&self) -> RawQueue {
        self.q.read().last().expect("a queue").clone()
    }
    pub fn cmd(&self, label: &str) -> Cmd {
        let turn = if line::inside() { None } else { self.line.turn(None) };
        Cmd::new(self, label, turn)
    }
    /// The same for who may lose interest while others keep the GPU busy. None: `stop` says so.
    pub fn cmd_unless(&self, label: &str, stop: &dyn Fn() -> bool) -> Option<Cmd> {
        let turn = if line::inside() { None } else { Some(self.line.turn(Some(stop))?) };
        Some(Cmd::new(self, label, turn))
    }
    /// A GPU that is slow (tests): what is committed from now on does not begin until the hold is dropped.
    #[doc(hidden)]
    pub fn hold(&self) -> Result<Hold> {
        let q = self.raw();
        let e = q.device().newSharedEvent().context("shared event")?;
        let cb = q.commandBuffer().context("command buffer")?;
        cb.encodeWaitForEvent_value(ProtocolObject::from_ref(&*e), 1);
        cb.commit();
        Ok(Hold(e))
    }
    /// Pooled private GPU texture.
    pub fn texture(&self, w: u32, h: u32, f: Fmt) -> Tex {
        Pool::texture(&self.pool, &TexDesc { w, h, fmt: f, ..Default::default() })
    }
    /// The same for a picture that only passes draw into (`TexDesc::drawn`).
    pub fn drawn(&self, w: u32, h: u32, f: Fmt) -> Tex {
        Pool::texture(&self.pool, &TexDesc { w, h, fmt: f, drawn: true, ..Default::default() })
    }
    pub fn texture_desc(&self, d: &TexDesc) -> Tex {
        Pool::texture(&self.pool, d)
    }
    /// CPU-visible buffer (shared storage).
    pub fn buffer(&self, len: usize) -> Buf {
        Pool::buffer(&self.pool, len)
    }
    pub fn buffer_with<T: bytemuck::Pod>(&self, data: &[T]) -> Buf {
        let b = self.buffer(std::mem::size_of_val(data).max(4));
        b.write(0, data);
        b
    }
    /// Immutable texture from CPU pixels.
    pub fn texture_from(&self, w: u32, h: u32, f: Fmt, data: &[u8]) -> Tex {
        let t = Pool::texture(&self.pool, &TexDesc { w, h, fmt: f, shared: true, ..Default::default() });
        t.upload(0, 0, w, h, data);
        t
    }
    /// 3D texture of RGBA32F texels (x fastest), read-only for the GPU.
    pub fn texture3d(&self, size: [u32; 3], rgba: &[[f32; 4]]) -> Tex {
        Pool::texture3d(&self.pool, size, rgba)
    }
    /// Memory held by idle pooled resources.
    pub fn pool_bytes(&self) -> u64 {
        self.pool.bytes()
    }
    /// Gives idle resources back, the longest unused first, until no more than so many bytes of them are left.
    pub fn shrink_pool(&self, to: u64) {
        self.pool.shrink(to)
    }
    /// Most memory idle resources may hold; the longest unused ones go first.
    pub fn set_pool_cap(&self, bytes: u64) {
        self.pool.set_cap(bytes)
    }
    /// For tests: behave as if the system had no memory left.
    #[doc(hidden)]
    pub fn refuse_allocations(&self, on: bool) {
        self.pool.set_refuse(on)
    }
}
fn raw_queue(d: &Device, label: &str) -> Result<RawQueue> {
    let q = d.newCommandQueue().context("command queue")?;
    q.setLabel(Some(&NSString::from_str(label)));
    Ok(q)
}
/// Runs f inside an Objective-C autorelease pool: wrap every iteration of long-running worker loops that touch Metal/CoreVideo.
pub fn autorelease<R>(f: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| f())
}
