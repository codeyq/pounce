//! Command buffers and encoders.
//!
//! A command buffer that meets a resource without memory behind it (`Tex::failure`) is not run: its encoders do nothing from then on, `commit`
//! tells the `on_done` callbacks and the returned `Fence` says why.
use crate::*;
use block2::RcBlock;
use std::any::Any;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Load {
    Clear([f64; 4]),
    Load,
    DontCare,
}
pub struct Target<'a> {
    pub tex: &'a Tex,
    pub load: Load,
    pub store: bool,
}
impl<'a> Target<'a> {
    pub fn clear(tex: &'a Tex, c: [f64; 4]) -> Self {
        Target { tex, load: Load::Clear(c), store: true }
    }
    pub fn keep(tex: &'a Tex) -> Self {
        Target { tex, load: Load::Load, store: true }
    }
    pub fn overwrite(tex: &'a Tex) -> Self {
        Target { tex, load: Load::DontCare, store: true }
    }
}
type Done = Vec<Box<dyn FnOnce(GpuTiming) + Send>>;
/// What the GPU may still use. Dropped when it has finished.
#[derive(Default)]
struct Keep {
    writing: Vec<Writing>,
    tex: Vec<Tex>,
    buf: Vec<Buf>,
    any: Vec<Box<dyn Any + Send>>,
}
pub struct Cmd {
    cb: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    /// Of which queue.
    queue: usize,
    pool: Arc<Pool>,
    keep: Keep,
    done: Done,
    chunk: Option<(Buf, usize)>,
    failed: Option<String>,
    /// Work that was put in, as far as who encodes counts it: what is too much for one command is left out (kernels of others).
    pub work: f64,
    /// How much of it since the last `split`.
    since: f64,
    /// Bytes of textures that may be held for it (`thrifty`; 0: as many as it takes), and that are.
    most: u64,
    held: u64,
    /// Parts of it that were handed over already.
    parts: Vec<Retained<ProtocolObject<dyn MTLCommandBuffer>>>,
    after: Vec<Fence>,
    /// What a test calls it: "gpu.<label>" goes wrong (`fault`).
    wrong: bool,
    /// The compute encoder that was used last, for the kernels that follow directly: an encoder of its own for each of sixty small ones costs more than
    /// they do. Its dispatches run one after the other, as those of encoders do.
    open: Option<Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>>,
    /// Kernels run beside each other (`Cmd::overlap`): what those since the last barrier use.
    beside: Beside,
    /// Its place among those that are begun or run (`line`).
    turn: Option<line::Turn>,
}
/// Textures that are read, textures that are written, buffers that are used: addresses, each at most once or twice.
#[derive(Default)]
struct Beside {
    on: bool,
    read: Vec<usize>,
    written: Vec<usize>,
    bufs: Vec<usize>,
    /// There was a kernel since the encoder began.
    any: bool,
    /// What the next kernel lists its own in (the memory of it is used again).
    spare: (Vec<(usize, usize)>, Vec<usize>),
}
impl Beside {
    fn fresh(&mut self) {
        self.read.clear();
        self.written.clear();
        self.bufs.clear();
        self.any = false
    }
}
static BUSY_US: AtomicU64 = AtomicU64::new(0);
/// GPU time of all command buffers of this process that have finished, in microseconds. The load is its growth per time.
pub fn busy_us() -> u64 {
    BUSY_US.load(Ordering::Relaxed)
}
#[derive(Copy, Clone, Debug, Default)]
pub struct GpuTiming {
    pub gpu_ms: f64,
    pub ok: bool,
}
/// A command buffer that was handed to the GPU.
struct Ran {
    cb: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    /// What it draws is only good if these were.
    after: Vec<Fence>,
    wrong: bool,
    /// What was handed over of it before.
    parts: Vec<Retained<ProtocolObject<dyn MTLCommandBuffer>>>,
}
fn ms(cb: &ProtocolObject<dyn MTLCommandBuffer>) -> f64 {
    (cb.GPUEndTime() - cb.GPUStartTime()) * 1e3
}
/// Handle to wait for a committed command buffer.
#[derive(Clone)]
pub struct Fence(std::result::Result<Arc<Ran>, String>);
// SAFETY: a committed MTLCommandBuffer may be waited on / queried from any thread.
unsafe impl Send for Fence {}
unsafe impl Sync for Fence {}
impl Fence {
    /// Until the GPU has finished; an error when it, or what it depends on, went wrong.
    pub fn wait(&self) -> Result<GpuTiming> {
        let r = self.0.as_ref().map_err(|e| anyhow!("{e}"))?;
        r.cb.waitUntilCompleted();
        for a in &r.after {
            a.wait()?;
        }
        if r.cb.status() == MTLCommandBufferStatus::Error || r.wrong {
            let why = r.cb.error().map(|e| e.localizedDescription().to_string());
            return Err(anyhow!(lost::Failed(why.unwrap_or_else(|| "injected".into()))));
        }
        Ok(GpuTiming { gpu_ms: ms(&r.cb) + r.parts.iter().map(|p| ms(p)).sum::<f64>(), ok: true })
    }
    /// It, and everything it depends on, went well. None: it is not finished yet.
    pub fn verdict(&self) -> Option<bool> {
        let Ok(r) = &self.0 else { return Some(false) };
        let own = match r.cb.status() {
            MTLCommandBufferStatus::Completed => Some(!r.wrong),
            MTLCommandBufferStatus::Error => Some(false),
            _ => None,
        };
        r.after.iter().map(Fence::verdict).fold(own, |a, b| match (a, b) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        })
    }
    /// It was handed to the GPU.
    pub(crate) fn is_running(&self) -> bool {
        self.0.is_ok()
    }
    pub fn is_done(&self) -> bool {
        self.0.as_ref().map_or(true, |r| matches!(r.cb.status(), MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error))
    }
}
/// Slice of transient constant data living until the command buffer completes.
#[derive(Clone)]
pub struct Slice {
    buf: Buf,
    off: usize,
    len: usize,
}
impl Slice {
    pub fn whole(b: &Buf) -> Slice {
        Slice { buf: b.clone(), off: 0, len: b.len() }
    }
    fn checked(&self) -> &Self {
        assert!(self.off + self.len <= self.buf.i.cap, "buffer slice out of range");
        self
    }
}

struct Payload(#[allow(dead_code)] Keep, Done, Option<line::Turn>);
impl Cmd {
    pub(crate) fn new(q: &Queue, label: &str, turn: Option<line::Turn>) -> Cmd {
        let cb = q.begin().expect("command buffer");
        line::begin();
        cb.setLabel(Some(&NSString::from_str(label)));
        count::add(|w| w.buffers += 1);
        let wrong = fault::any() && (fault::take(&format!("gpu.{label}")) || lost::pretended());
        Cmd {
            cb,
            queue: q.no,
            pool: q.pool.clone(),
            keep: Keep::default(),
            done: vec![],
            chunk: None,
            failed: None,
            work: 0.0,
            since: 0.0,
            most: 0,
            held: 0,
            parts: vec![],
            after: vec![],
            wrong,
            open: None,
            beside: Beside::default(),
            turn,
        }
    }
    /// This draws with what another command buffer draws (on this queue, handed over before): when that goes wrong, so has this.
    pub fn after(&mut self, f: &Fence) {
        if f.verdict() != Some(true) {
            self.after.push(f.clone())
        }
    }
    /// Keep anything alive until the GPU finishes (pixel buffers, frames, pooled resources).
    pub fn keep(&mut self, x: impl Any + Send) {
        self.keep.any.push(Box::new(x))
    }
    /// Called once on another thread: when the GPU has finished, or with `ok` = false when the commands are not run (dropped, failed).
    pub fn on_done(&mut self, f: impl FnOnce(GpuTiming) + Send + 'static) {
        self.done.push(Box::new(f))
    }
    fn hold_tex(&mut self, t: &Tex) {
        if let Some(e) = &t.0.failed {
            self.fail(e)
        }
        if self.most > 0 && !self.keep.tex.iter().any(|l| l.ptr_eq(t)) {
            self.held += t.allocated()
        }
        // the same texture is often bound to many slots in a row
        if !self.keep.tex.last().is_some_and(|l| l.ptr_eq(t)) {
            match t.0.writers.as_ref().map(Writers::begin) {
                Some(Some(w)) => self.keep.writing.push(w),
                Some(None) => self.fail("a texture that was taken to write a picture, after the picture was finished"),
                None => {}
            }
            self.keep.tex.push(t.clone())
        }
    }
    /// `t` is about to be written.
    fn hold_written(&mut self, t: &Tex) {
        if !t.0.writable {
            self.fail("a finished picture cannot be drawn into")
        }
    }
    fn hold_buf(&mut self, b: &Buf) {
        if let Some(e) = &b.i.failed {
            self.fail(e)
        }
        if !self.keep.buf.last().is_some_and(|l| Arc::ptr_eq(&l.i, &b.i)) {
            self.keep.buf.push(b.clone())
        }
    }
    fn fail(&mut self, e: &str) {
        self.close();
        self.failed.get_or_insert_with(|| e.into());
    }
    /// Work of the system goes in here, after everything before it: `f` is handed the command buffer itself, adds to it, and neither commits nor waits for it.
    pub fn by_others(&mut self, f: impl FnOnce(&ProtocolObject<dyn MTLCommandBuffer>)) {
        self.close();
        f(&self.cb)
    }
    /// Something else than a kernel comes.
    fn close(&mut self) {
        if let Some(e) = self.open.take() {
            e.endEncoding()
        }
        self.beside.fresh()
    }
    /// From here on kernels run beside each other and only wait for those whose results they read, or whose place they write over; `false`: one after the
    /// other again. For work that has parts that do not depend on each other, encoded side by side: a wait is one for everything before it.
    /// What the kernels write must be textures or whole buffers of the pool, none of them seen in two ways (a view of the other). What it was before.
    pub fn overlap(&mut self, on: bool) -> bool {
        let was = self.beside.on;
        if on != was {
            self.close();
            self.beside.on = on
        }
        was
    }
    pub fn transient<T: bytemuck::Pod>(&mut self, data: &[T]) -> Slice {
        let n = std::mem::size_of_val(data).max(16);
        let need = n.next_multiple_of(256);
        const CHUNK: usize = 1 << 18;
        if need > CHUNK / 2 {
            let b = Pool::buffer(&self.pool, need);
            b.write(0, data);
            self.hold_buf(&b);
            return Slice { buf: b, off: 0, len: n };
        }
        if self.chunk.as_ref().is_none_or(|(_, o)| o + need > CHUNK) {
            let b = Pool::buffer(&self.pool, CHUNK);
            self.hold_buf(&b);
            self.chunk = Some((b, 0));
        }
        let (b, o) = self.chunk.as_mut().expect("just made");
        let s = Slice { buf: b.clone(), off: *o, len: n };
        b.write(*o, data);
        *o += need;
        s
    }
    pub fn render<R>(&mut self, label: &str, targets: &[Target], f: impl FnOnce(&mut RenderEnc) -> R) -> R {
        let d = MTLRenderPassDescriptor::new();
        for (i, t) in targets.iter().enumerate() {
            assert!(i < 8, "a pass has at most 8 targets");
            self.hold_tex(t.tex);
            self.hold_written(t.tex);
            // SAFETY: i < 8 color attachments.
            let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(i) };
            a.setTexture(Some(t.tex.raw()));
            match t.load {
                Load::Clear(c) => {
                    a.setLoadAction(MTLLoadAction::Clear);
                    a.setClearColor(MTLClearColor { red: c[0], green: c[1], blue: c[2], alpha: c[3] })
                }
                Load::Load => a.setLoadAction(MTLLoadAction::Load),
                Load::DontCare => a.setLoadAction(MTLLoadAction::DontCare),
            }
            a.setStoreAction(if t.store { MTLStoreAction::Store } else { MTLStoreAction::DontCare });
        }
        self.close();
        let e = self.failed.is_none().then(|| self.cb.renderCommandEncoderWithDescriptor(&d).expect("render encoder"));
        if let Some(e) = &e {
            count::pass(label, targets);
            e.setLabel(Some(&NSString::from_str(label)));
        }
        f(&mut RenderEnc { e, cmd: self, ready: false })
    }
    pub fn compute<R>(&mut self, label: &str, f: impl FnOnce(&mut ComputeEnc) -> R) -> R {
        if self.failed.is_none() && self.open.is_none() {
            count::add(|w| w.encoders += 1);
            let kind = if self.beside.on { MTLDispatchType::Concurrent } else { MTLDispatchType::Serial };
            self.open = Some(self.cb.computeCommandEncoderWithDispatchType(kind).expect("compute encoder"));
        }
        if let Some(e) = &self.open {
            count::kernel(label);
            // (how a trace tells them apart)
            e.pushDebugGroup(&NSString::from_str(label));
        }
        let (bound, bufs) = std::mem::take(&mut self.beside.spare);
        f(&mut ComputeEnc { e: self.open.clone(), cmd: self, cur: None, finished: 0, bytes: [0; 16], bound, bufs })
    }
    fn blit(&mut self, f: impl FnOnce(&ProtocolObject<dyn MTLBlitCommandEncoder>)) {
        self.close();
        if self.failed.is_none() {
            let e = self.cb.blitCommandEncoder().expect("blit encoder");
            count::add(|w| w.copies += 1);
            f(&e);
            e.endEncoding();
        }
    }
    pub fn mipmaps(&mut self, t: &Tex) {
        self.hold_tex(t);
        self.hold_written(t);
        self.blit(|e| e.generateMipmapsForTexture(t.raw()));
    }
    /// Copy a whole texture (same size and format).
    pub fn copy(&mut self, src: &Tex, dst: &Tex) {
        assert!(src.width() == dst.width() && src.height() == dst.height() && src.format() == dst.format(), "texture copy mismatch");
        self.hold_tex(src);
        self.hold_tex(dst);
        self.hold_written(dst);
        // SAFETY: identical dimensions checked above.
        self.blit(|e| unsafe { e.copyFromTexture_toTexture(src.raw(), dst.raw()) });
    }
    /// The part of a texture that begins at `from` and is as large as `dst`.
    pub fn copy_part(&mut self, src: &Tex, from: [u32; 2], dst: &Tex) {
        let (w, h) = (dst.width(), dst.height());
        assert!(from[0] + w <= src.width() && from[1] + h <= src.height() && src.format() == dst.format(), "texture copy mismatch");
        self.hold_tex(src);
        self.hold_tex(dst);
        self.hold_written(dst);
        let (o, s) = (MTLOrigin { x: from[0] as usize, y: from[1] as usize, z: 0 }, MTLSize { width: w as usize, height: h as usize, depth: 1 });
        // SAFETY: the part lies in the source, as checked above, and fills the destination.
        self.blit(|e| unsafe { e.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(src.raw(), 0, 0, o, s, dst.raw(), 0, 0, MTLOrigin { x: 0, y: 0, z: 0 }) });
    }
    pub fn copy_to_buffer(&mut self, src: &Tex, dst: &Buf) {
        self.copy_part_to_buffer(src, [0, 0, src.width(), src.height()], dst)
    }
    /// A part of a texture (left, top, width, height), its rows one behind the other.
    pub fn copy_part_to_buffer(&mut self, src: &Tex, [x, y, w, h]: [u32; 4], dst: &Buf) {
        assert!(x.checked_add(w).is_some_and(|e| e <= src.width()) && y.checked_add(h).is_some_and(|e| e <= src.height()) && w > 0 && h > 0, "readback out of range");
        let (w, h) = (w as usize, h as usize);
        let bpr = w * bytes_per_pixel(src.format());
        assert!(dst.len() >= bpr * h, "readback buffer too small");
        self.hold_tex(src);
        self.hold_buf(dst);
        let (o, s) = (MTLOrigin { x: x as usize, y: y as usize, z: 0 }, MTLSize { width: w, height: h, depth: 1 });
        // SAFETY: destination size checked above.
        self.blit(|e| unsafe {
            e.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(src.raw(), 0, 0, o, s, dst.raw(), 0, bpr, bpr * h)
        });
    }
    pub(crate) fn raw(&mut self) -> &ProtocolObject<dyn MTLCommandBuffer> {
        self.close();
        &self.cb
    }
    /// Work that was put in, as `work` counts it: what is there since the last time is handed to the GPU when it is more than `most`, and what comes goes on
    /// behind it. A command that takes too long is given up by the system; several short ones are not, and everybody else has a turn in between.
    pub fn did(&mut self, work: f64, most: f64) {
        self.work += work;
        self.since += work;
        if self.since > most {
            self.split()
        }
    }
    /// For one picture that is large and that nobody waits for: not more than about so many bytes of textures are held for it. Without this all that it is made of on
    /// its way is held until it is there: a photo of 60 megapixels, through ten effects, is ten gigabytes.
    pub fn thrifty(&mut self, most: u64) {
        self.most = most
    }
    pub fn is_thrifty(&self) -> bool {
        self.most > 0
    }
    /// Between two steps: where that was said and too much is held, what was put in is run and waited for, and what nobody else holds is free for the next step.
    pub fn room(&mut self) {
        if self.most == 0 || self.held <= self.most {
            return;
        }
        let n = self.parts.len();
        self.split();
        if self.parts.len() == n {
            return;
        }
        // (what `split` holds for it)
        let k = self.keep.any.pop();
        if let Some(p) = self.parts.last() {
            p.waitUntilCompleted()
        }
        if let Some(k) = k.and_then(|k| k.downcast::<Arc<Mutex<Payload>>>().ok()) {
            let gone = std::mem::take(&mut k.lock().0);
            drop(gone)
        }
        self.held = 0;
        self.pool.shrink(self.most)
    }
    fn split(&mut self) {
        self.close();
        let Some(cb) = self.cb.commandQueue().commandBuffer().filter(|_| self.failed.is_none()) else { return };
        cb.setLabel(self.cb.label().as_deref());
        count::add(|w| w.buffers += 1);
        self.since = 0.0;
        // what it uses lives until it has finished, whatever becomes of the rest, and as long as the rest is there
        let mut k = std::mem::take(&mut self.keep);
        self.keep.writing = std::mem::take(&mut k.writing);
        let k = Arc::new(Mutex::new(Payload(k, vec![], None)));
        self.keep.any.push(Box::new(k.clone()));
        let block = RcBlock::new(move |cb: NonNull<ProtocolObject<dyn MTLCommandBuffer>>| {
            let _until_here = &k;
            // SAFETY: Metal passes a valid command buffer to its completion handler.
            let cb = unsafe { cb.as_ref() };
            if let Some(e) = cb.error() {
                let name = cb.label().map(|l| l.to_string()).unwrap_or_default();
                loge!("gpu", "a part of a command failed: {} ('{name}')", e.localizedDescription())
            }
            BUSY_US.fetch_add((ms(cb) * 1e3).max(0.0) as u64, Ordering::Relaxed);
        });
        // SAFETY: the block is copied by Metal; its captures are Send.
        unsafe { self.cb.addCompletedHandler(RcBlock::as_ptr(&block)) };
        self.cb.commit();
        let part = std::mem::replace(&mut self.cb, cb);
        // (a test that lets a part of it go wrong: "gpu.<label>.part")
        let wrong = fault::any() && fault::take(&format!("gpu.{}.part", part.label().map(|l| l.to_string()).unwrap_or_default()));
        self.after.push(Fence(Ok(Arc::new(Ran { cb: part.clone(), after: vec![], wrong, parts: vec![] }))));
        self.parts.push(part)
    }
    pub(crate) fn raw_retained(&mut self) -> Retained<ProtocolObject<dyn MTLCommandBuffer>> {
        self.close();
        self.cb.clone()
    }
    pub fn commit(mut self) -> Fence {
        self.close();
        if let Some(e) = self.failed.take() {
            loge!("gpu", "commands not run: {e}");
            return Fence(Err(e));
        }
        let done = std::mem::take(&mut self.done);
        let payload = Mutex::new(Some(Payload(std::mem::take(&mut self.keep), done, self.turn.take())));
        let (after, wrong, queue) = (self.after.clone(), self.wrong, self.queue);
        let parts = std::mem::take(&mut self.parts);
        let earlier = parts.clone();
        let block = RcBlock::new(move |cb: NonNull<ProtocolObject<dyn MTLCommandBuffer>>| {
            // SAFETY: Metal passes a valid command buffer to its completion handler.
            let cb = unsafe { cb.as_ref() };
            // what it depends on was handed over before on the same queue: it has finished
            let own = cb.status() != MTLCommandBufferStatus::Error && !wrong;
            let ok = own && after.iter().all(|f| f.verdict() != Some(false));
            if own == ok {
                lost::ended(queue, own)
            }
            if !ok {
                let why = cb.error().map(|e| e.localizedDescription().to_string());
                // (which work it was: a GPU that hangs takes that of every program with it, and says nothing more)
                let name = cb.label().map(|l| l.to_string()).unwrap_or_default();
                loge!("gpu", "command buffer failed: {} ('{name}')", why.unwrap_or_else(|| "what it draws with failed".into()))
            }
            if let Some(Payload(mut k, done, _turn)) = payload.lock().take() {
                // callbacks may finish the pictures
                k.writing.clear();
                let own = ms(cb);
                let t = GpuTiming { gpu_ms: own + earlier.iter().map(|p| ms(p)).sum::<f64>(), ok };
                BUSY_US.fetch_add((own * 1e3).max(0.0) as u64, Ordering::Relaxed);
                finish(done, t);
                drop(k);
            }
        });
        // SAFETY: the block is copied by Metal; its captures are Send.
        unsafe { self.cb.addCompletedHandler(RcBlock::as_ptr(&block)) };
        self.cb.commit();
        Fence(Ok(Arc::new(Ran { cb: self.cb.clone(), after: std::mem::take(&mut self.after), wrong: self.wrong, parts })))
    }
}
impl Drop for Cmd {
    /// Commands that are not run any more (an error on the way, a panic, a failure) say so to whoever waits for them.
    fn drop(&mut self) {
        // (also while a panic unwinds)
        self.close();
        line::end();
        let done = std::mem::take(&mut self.done);
        if !done.is_empty() {
            // never on this thread: callers may hold locks the callbacks take
            sys::spawn("gpu.failed", sys::Qos::UserInitiated, move || finish(done, GpuTiming::default()));
        }
    }
}
/// Runs on a thread of Metal: a panic must not unwind into it.
fn finish(done: Done, t: GpuTiming) {
    struct Told;
    impl Drop for Told {
        fn drop(&mut self) {
            line::end()
        }
    }
    line::begin();
    let _told = Told;
    for f in done {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(t))).is_err() {
            loge!("gpu", "a completion callback panicked")
        }
    }
}

// Encoders end when they are dropped, also while a panic unwinds: Metal aborts the process when one is released without `endEncoding`.
pub struct RenderEnc<'c> {
    e: Option<Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>>,
    cmd: &'c mut Cmd,
    /// A pipeline is set.
    ready: bool,
}
impl Drop for RenderEnc<'_> {
    fn drop(&mut self) {
        self.end()
    }
}
impl RenderEnc<'_> {
    fn end(&mut self) {
        if let Some(e) = self.e.take() {
            e.endEncoding()
        }
    }
    /// The encoder, unless the command buffer has failed.
    fn on(&mut self) -> Option<&ProtocolObject<dyn MTLRenderCommandEncoder>> {
        if self.cmd.failed.is_some() {
            self.end()
        }
        self.e.as_deref()
    }
    pub fn pipeline(&mut self, p: &RenderPso) {
        self.ready = true;
        if let Some(e) = self.on() {
            e.setRenderPipelineState(&p.0)
        }
    }
    pub fn tex(&mut self, i: usize, t: &Tex) {
        assert!(i < 128);
        self.cmd.hold_tex(t);
        count::read(t);
        if let Some(e) = self.on() {
            // SAFETY: index bounded; the texture is kept alive by the Cmd.
            unsafe { e.setFragmentTexture_atIndex(Some(t.raw()), i) }
        }
    }
    pub fn sampler(&mut self, i: usize, s: Samp) {
        assert!(i < 16);
        if let Some(e) = self.on() {
            // SAFETY: index bounded.
            unsafe { e.setFragmentSamplerState_atIndex(Some(gpu().sampler(s)), i) }
        }
    }
    /// Constant data for the fragment stage (any size).
    pub fn fs<T: bytemuck::Pod>(&mut self, i: usize, data: &[T]) {
        let s = self.cmd.transient(data);
        self.fs_slice(i, &s)
    }
    pub fn vs<T: bytemuck::Pod>(&mut self, i: usize, data: &[T]) {
        let s = self.cmd.transient(data);
        self.vs_slice(i, &s)
    }
    pub fn fs_slice(&mut self, i: usize, s: &Slice) {
        assert!(i < 31);
        self.cmd.hold_buf(&s.checked().buf);
        if let Some(e) = self.on() {
            // SAFETY: index and offset bounded; the buffer is kept alive by the Cmd.
            unsafe { e.setFragmentBuffer_offset_atIndex(Some(s.buf.raw()), s.off, i) }
        }
    }
    pub fn vs_slice(&mut self, i: usize, s: &Slice) {
        assert!(i < 31);
        self.cmd.hold_buf(&s.checked().buf);
        if let Some(e) = self.on() {
            // SAFETY: index and offset bounded; the buffer is kept alive by the Cmd.
            unsafe { e.setVertexBuffer_offset_atIndex(Some(s.buf.raw()), s.off, i) }
        }
    }
    pub fn scissor(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if let Some(e) = self.on() {
            e.setScissorRect(MTLScissorRect { x: x as usize, y: y as usize, width: w as usize, height: h as usize })
        }
    }
    pub fn viewport(&mut self, x: f64, y: f64, w: f64, h: f64) {
        if let Some(e) = self.on() {
            e.setViewport(MTLViewport { originX: x, originY: y, width: w, height: h, znear: 0.0, zfar: 1.0 })
        }
    }
    /// Full-screen triangle (vertex shader generates positions from vertex_id).
    pub fn triangle(&mut self) {
        self.draw(Prim::Triangle, 3, 1)
    }
    pub fn draw(&mut self, p: Prim, vertices: usize, instances: usize) {
        self.draw_instances(p, vertices, 0, instances)
    }
    /// Instanced draw of the instance range `first..first + instances` (`[[instance_id]]` starts at `first`).
    pub fn draw_instances(&mut self, p: Prim, vertices: usize, first: usize, instances: usize) {
        if vertices == 0 || instances == 0 {
            return;
        }
        // Metal crashes without one
        assert!(self.ready, "draw without pipeline");
        let t = match p {
            Prim::Triangle => MTLPrimitiveType::Triangle,
            Prim::Strip => MTLPrimitiveType::TriangleStrip,
            Prim::Line => MTLPrimitiveType::Line,
            Prim::Point => MTLPrimitiveType::Point,
        };
        if let Some(e) = self.on() {
            count::draw();
            // SAFETY: vertex pulling shaders index buffers by vertex/instance id within the ranges given here.
            unsafe { e.drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(t, 0, vertices, instances, first) }
        }
    }
    /// Programmable-blending barrier for overlapping draws that read [[color(n)]] is implicit on Apple GPUs; this marks a debug group.
    pub fn marker(&mut self, s: &str) {
        if let Some(e) = self.on() {
            e.insertDebugSignpost(&NSString::from_str(s))
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Prim {
    Triangle,
    Strip,
    Line,
    Point,
}

pub struct ComputeEnc<'c> {
    e: Option<Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>>,
    cmd: &'c mut Cmd,
    cur: Option<ComputePso>,
    /// Slots that hold what no kernel writes: a finished picture, one that only passes draw into. One bit each.
    finished: u128,
    /// Bytes of a pixel of what the first slots hold.
    bytes: [u8; 16],
    /// Slots and addresses of textures, addresses of buffers, when kernels run beside each other.
    bound: Vec<(usize, usize)>,
    bufs: Vec<usize>,
}
impl Drop for ComputeEnc<'_> {
    fn drop(&mut self) {
        // the encoder stays for the next kernel (`Cmd::open`)
        if let (Some(e), None) = (self.e.take(), &self.cmd.failed) {
            e.popDebugGroup()
        }
        self.bound.clear();
        self.bufs.clear();
        self.cmd.beside.spare = (std::mem::take(&mut self.bound), std::mem::take(&mut self.bufs))
    }
}
impl ComputeEnc<'_> {
    fn on(&mut self) -> Option<&ProtocolObject<dyn MTLComputeCommandEncoder>> {
        if self.cmd.failed.is_some() {
            // (it has ended)
            self.e = None
        }
        self.e.as_deref()
    }
    pub fn pipeline(&mut self, p: &ComputePso) {
        self.cur = Some(p.clone());
        if let Some(e) = self.on() {
            e.setComputePipelineState(&p.inner)
        }
    }
    pub fn tex(&mut self, i: usize, t: &Tex) {
        assert!(i < 128);
        self.cmd.hold_tex(t);
        self.finished = self.finished & !(1 << i) | u128::from(!t.writable()) << i;
        if self.cur.as_ref().is_some_and(|p| p.writes >> i & 1 == 0) {
            count::read(t)
        }
        if let Some(b) = self.bytes.get_mut(i) {
            *b = bytes_per_pixel(t.format()) as u8
        }
        if self.cmd.beside.on {
            self.bound.retain(|b| b.0 != i);
            self.bound.push((i, Arc::as_ptr(&t.0) as usize))
        }
        if let Some(e) = self.on() {
            // SAFETY: index bounded; kept alive by the Cmd.
            unsafe { e.setTexture_atIndex(Some(t.raw()), i) }
        }
    }
    /// Bytes that one thread of the kernel writes.
    fn writes(&self) -> usize {
        let w = self.cur.as_ref().map_or(0, |p| p.writes);
        self.bytes.iter().enumerate().filter(|x| w >> x.0 & 1 == 1).map(|x| *x.1 as usize).sum()
    }
    /// A kernel writes nothing that others may be reading as finished.
    fn check(&mut self) {
        if self.cur.as_ref().is_some_and(|p| p.writes & self.finished != 0) {
            self.cmd.fail("a finished picture, or one that only passes draw into, cannot be written by a kernel")
        }
    }
    pub fn sampler(&mut self, i: usize, s: Samp) {
        assert!(i < 16);
        if let Some(e) = self.on() {
            // SAFETY: index bounded.
            unsafe { e.setSamplerState_atIndex(Some(gpu().sampler(s)), i) }
        }
    }
    pub fn data<T: bytemuck::Pod>(&mut self, i: usize, d: &[T]) {
        let s = self.cmd.transient(d);
        self.slice(i, &s)
    }
    pub fn slice(&mut self, i: usize, s: &Slice) {
        assert!(i < 31);
        self.cmd.hold_buf(&s.checked().buf);
        if let Some(e) = self.on() {
            // SAFETY: index and offset bounded; the buffer is kept alive by the Cmd.
            unsafe { e.setBuffer_offset_atIndex(Some(s.buf.raw()), s.off, i) }
        }
    }
    pub fn buf(&mut self, i: usize, b: &Buf) {
        if self.cmd.beside.on {
            self.bufs.push(Arc::as_ptr(&b.i) as usize)
        }
        self.slice(i, &Slice::whole(b))
    }
    /// How many kernels begin when this one does not begin with those before: 1, or 0.
    fn wait(&mut self) -> u64 {
        let w = self.cur.as_ref().map_or(0, |p| p.writes);
        let (true, Some(e), b) = (self.cmd.beside.on, &self.e, &mut self.cmd.beside) else { return 1 };
        let written = |slot: usize| slot < 128 && w >> slot & 1 == 1;
        let meets = self.bound.iter().any(|(i, t)| b.written.contains(t) || written(*i) && b.read.contains(t))
            || self.bufs.iter().any(|x| b.bufs.contains(x));
        let first = !b.any;
        if meets {
            e.memoryBarrierWithScope(MTLBarrierScope::Textures | MTLBarrierScope::Buffers);
            b.fresh()
        }
        for (i, t) in &self.bound {
            if written(*i) { b.written.push(*t) } else { b.read.push(*t) }
        }
        b.bufs.extend(&self.bufs);
        b.any = true;
        (first || meets) as u64
    }
    pub fn threadgroup_memory(&mut self, i: usize, bytes: usize) {
        assert!(i < 8);
        if let Some(e) = self.on() {
            // SAFETY: index bounded, length multiple of 16.
            unsafe { e.setThreadgroupMemoryLength_atIndex(bytes.next_multiple_of(16), i) }
        }
    }
    /// One thread per pixel of a w×h grid.
    pub fn dispatch(&mut self, w: usize, h: usize) {
        if w == 0 || h == 0 {
            return;
        }
        self.check();
        let bytes = self.writes();
        let p = self.cur.as_ref().expect("dispatch without pipeline");
        let (tw, th) = (p.tew, (p.max / p.tew).max(1));
        let turns = self.wait();
        if let Some(e) = self.on() {
            count::dispatch(w, h, bytes, turns);
            let grid = MTLSize { width: w, height: h, depth: 1 };
            e.dispatchThreads_threadsPerThreadgroup(grid, MTLSize { width: tw, height: th, depth: 1 })
        }
    }
    pub fn dispatch_groups(&mut self, gw: usize, gh: usize, tw: usize, th: usize) {
        self.check();
        let bytes = self.writes();
        let turns = self.wait();
        if let Some(e) = self.on() {
            count::dispatch(gw * tw, gh * th, bytes, turns);
            let groups = MTLSize { width: gw, height: gh, depth: 1 };
            e.dispatchThreadgroups_threadsPerThreadgroup(groups, MTLSize { width: tw, height: th, depth: 1 })
        }
    }
}
