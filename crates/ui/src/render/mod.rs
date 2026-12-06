//! Renderer: plays a recorded frame into a Metal render pass.
pub mod atlas;
pub mod icons;
pub mod list;
pub mod png;

pub use list::*;

use crate::color::Color;
use pn_base::{Result, loge};
use pn_gpu::{Blend, Cmd, Fmt, GpuTiming, Lib, PipelineDesc, Prim, RenderEnc, RenderPso, Samp, Slice, Target, Tex, TexDesc, fmt, gpu};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

const PRELUDE: &str = include_str!("prelude.metal");
const UI: &str = include_str!("ui.metal");

/// Constants every custom shader finds in `buffer(1)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiFrame {
    pub size: [f32; 2],
    pub scale: f32,
    /// 1 = Display P3 target, 0 = sRGB.
    pub wide: u32,
    pub headroom: f32,
    pub time: f32,
    pub pad: [f32; 2],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct UiQuad {
    rect: [f32; 4],
    clip: [f32; 4],
    clip_radii: [f32; 4],
    radii: [f32; 4],
}

/// A page-provided fragment shader drawn inside the UI pass.
///
/// `source` is MSL appended to the toolkit prelude (see docs/UI_TOOLKIT.md). The fragment function receives `UiV v [[stage_in]]`, its
/// uniforms in `buffer(0)`, `UiFrame` in `buffer(1)`, extra data buffers from `buffer(2)`, textures from `texture(0)` and the samplers
/// 0 = linear, 1 = nearest, 2 = linear repeat. Return `ui_out(v, rgb, alpha)` with target-encoded color (`ui_color`, `ui_linear`).
pub struct Shader {
    label: String,
    fs: String,
    src: String,
    /// Straight to the target without blending (opaque video).
    blend: Blend,
}
impl Shader {
    pub fn new(fs: &str, source: &str) -> Arc<Shader> {
        Arc::new(Shader { label: format!("ui.{fs}"), fs: fs.into(), src: format!("{PRELUDE}\n{source}"), blend: Blend::Premul })
    }
    /// Compile now (otherwise compiled on first use). Returns compiler diagnostics on failure.
    pub fn check(&self) -> Result<()> {
        self.pso(fmt::RGBA8).map(|_| ())
    }
    /// The same ahead of the first use, for a window of this format.
    pub fn warm(&self, f: Fmt) -> Result<()> {
        self.pso(f).map(drop)
    }
    fn pso(&self, f: Fmt) -> Result<RenderPso> {
        let lib = gpu().compile(&self.label, &self.src)?;
        gpu().render_pipeline(&lib, &PipelineDesc { vs: "ui_quad_vs", fs: &self.fs, color: &[f], blend: self.blend, constants: &[] })
    }
}
/// Work ahead of the UI pass (`Painter::prepass`).
pub type Prepass = Box<dyn FnMut(&mut Prep)>;
pub struct Prep<'a> {
    pub cmd: &'a mut Cmd,
    /// Format and size in device pixels of the color attachment that the UI pass will draw into.
    pub format: Fmt,
    pub size: [u32; 2],
    pub frame: UiFrame,
}
/// Arbitrary encoder code inside the UI pass.
pub type Hook = Box<dyn Fn(&mut HookPass)>;
pub struct HookPass<'a, 'c> {
    pub enc: &'a mut RenderEnc<'c>,
    /// Hook rect in device pixels (x0, y0, x1, y1).
    pub rect: [f32; 4],
    /// Scissor already applied (device pixels).
    pub clip: [f32; 4],
    /// Format of the color attachment; build pipelines for it with `Blend::Premul`.
    pub format: Fmt,
    pub frame: UiFrame,
}

/// How a frame is encoded.
#[derive(Copy, Clone, Debug)]
pub struct FrameOpts {
    pub clear: Color,
    /// Target is Display P3 (else sRGB).
    pub wide: bool,
    pub headroom: f32,
    pub time: f32,
}
pub struct Renderer {
    lib: Lib,
    mask: Option<(u32, Tex)>,
    emoji: Option<(u32, Tex)>,
    dummy: Tex,
    gpu_us: Arc<AtomicU64>,
    /// Of which the textures are (`lost::lives`).
    life: u32,
}
/// The renderer of a window that is about to be made, with its pipelines for both formats of drawables.
static AHEAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// Compile what a window's first frame needs on a thread of its own, while the thread that will draw it makes everything else (a first start on a Mac takes
/// a quarter of a second for it). The next `Renderer::new` waits for what is left of it.
pub fn ahead() {
    let t = pn_base::sys::spawn("pounce.first", pn_base::sys::Qos::UserInteractive, || {
        if let Err(e) = Renderer::made().and_then(|r| [fmt::BGR10A2, fmt::RGBA16F].into_iter().try_for_each(|f| r.warm(f))) {
            pn_base::loge!("ui", "shaders of the interface ahead: {e:#}")
        }
    });
    *AHEAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
    crate::text::ahead();
}
impl Renderer {
    pub fn new() -> Result<Renderer> {
        let ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = ahead {
            let _ = t.join();
        }
        Renderer::made()
    }
    fn made() -> Result<Renderer> {
        let lib = gpu().compile("ui", &format!("{PRELUDE}\n{UI}"))?;
        let life = pn_gpu::lost::lives();
        Ok(Renderer { lib, mask: None, emoji: None, dummy: gpu().main.texture_from(1, 1, fmt::RGBA8, &[0; 4]), gpu_us: Arc::default(), life })
    }
    fn pso(&self, f: Fmt) -> Result<RenderPso> {
        gpu().render_pipeline(&self.lib, &PipelineDesc { vs: "ui_vs", fs: "ui_fs", color: &[f], blend: Blend::Premul, constants: &[] })
    }
    /// Large plain rects. Consecutive opaque ones hide each other before anything is shaded.
    fn flat_pso(&self, f: Fmt, opaque: bool) -> Result<RenderPso> {
        gpu().render_pipeline(
            &self.lib,
            &PipelineDesc {
                vs: "ui_flat_vs",
                fs: "ui_flat_fs",
                color: &[f],
                blend: if opaque { Blend::None } else { Blend::Premul },
                constants: &[],
            },
        )
    }
    /// Compile the pipelines for a target format ahead of the first frame.
    pub fn warm(&self, f: Fmt) -> Result<()> {
        self.flat_pso(f, true)?;
        self.flat_pso(f, false)?;
        self.pso(f).map(|_| ())
    }
    /// GPU time of the most recently finished frame in milliseconds.
    pub fn gpu_ms(&self) -> f64 {
        f64::from_bits(self.gpu_us.load(Ordering::Relaxed))
    }
    fn sync_atlas(a: &mut atlas::Atlas, slot: &mut Option<(u32, Tex)>, f: Fmt) -> Tex {
        if slot.as_ref().is_none_or(|(g, _)| *g != a.generation) {
            // A fresh texture: frames in flight keep the old one alive.
            *slot = Some((a.generation, gpu().main.texture_desc(&TexDesc { w: a.w, h: a.h, fmt: f, shared: true, ..Default::default() })));
            a.all_dirty();
        }
        let t = slot.as_ref().unwrap().1.clone();
        for (r, d) in a.take_uploads() {
            t.upload(r[0], r[1], r[2], r[3], &d);
        }
        t
    }
    /// Encode a finished painter frame into `target`.
    pub fn encode(&mut self, cmd: &mut Cmd, target: &Tex, p: &mut Painter, o: &FrameOpts) -> Result<()> {
        let f = target.format();
        let life = pn_gpu::lost::lives();
        if life != self.life {
            // everything on the GPU was made anew: the letters are there as they were drawn
            (self.life, self.mask, self.emoji, self.dummy) = (life, None, None, gpu().main.texture_from(1, 1, fmt::RGBA8, &[0; 4]));
        }
        // indexed by the state below: anything, plain translucent, plain opaque
        let psos = [self.pso(f)?, self.flat_pso(f, false)?, self.flat_pso(f, true)?];
        let mask = Self::sync_atlas(&mut p.mask, &mut self.mask, fmt::R8);
        let emoji = Self::sync_atlas(&mut p.emoji, &mut self.emoji, fmt::RGBA8);
        let (tw, th) = (target.width(), target.height());
        let frame = UiFrame {
            size: [tw as f32, th as f32],
            scale: p.scale,
            wide: o.wide as u32,
            headroom: o.headroom,
            time: o.time,
            pad: [0.0; 2],
        };
        for pre in &mut p.pre {
            pre(&mut Prep { cmd, format: f, size: [tw, th], frame });
        }
        // One instance buffer for all layers.
        let total: usize = p.layers.iter().map(|l| l.insts.len()).sum();
        let insts = {
            let b = gpu().main.buffer((total * std::mem::size_of::<Inst>()).max(256));
            let mut off = 0;
            for l in &p.layers {
                b.write(off, &l.insts);
                off += std::mem::size_of_val(&l.insts[..]);
            }
            Slice::whole(&b)
        };
        let frame_s = cmd.transient(&[frame]);
        let clips = cmd.transient(&p.clips);
        let points = cmd.transient(if p.points.is_empty() { &[[0f32; 2]] } else { &p.points });
        let clear = o.clear;
        let c = [clear.r as f64, clear.g as f64, clear.b as f64, clear.a as f64];
        let dummy = self.dummy.clone();
        let timing = self.gpu_us.clone();
        cmd.on_done(move |t: GpuTiming| timing.store(t.gpu_ms.to_bits(), Ordering::Relaxed));
        cmd.render("ui", &[Target::clear(target, c)], |e| {
            let bind = |e: &mut RenderEnc| {
                e.scissor(0, 0, tw, th);
                e.vs_slice(0, &insts);
                e.vs_slice(1, &frame_s);
                e.vs_slice(2, &clips);
                e.fs_slice(0, &insts);
                e.fs_slice(1, &frame_s);
                e.fs_slice(2, &clips);
                e.fs_slice(3, &points);
                e.tex(0, &mask);
                e.tex(1, &emoji);
                for i in 0..8 {
                    e.tex(2 + i, &dummy);
                }
                e.sampler(0, Samp::Linear);
                e.sampler(1, Samp::Nearest);
            };
            let mut bound = false;
            let mut set = usize::MAX;
            let mut base = 0usize;
            for l in &p.layers {
                for op in &l.ops {
                    match op {
                        Op::Batch { first, count, tex } => {
                            if !bound {
                                bind(e);
                                bound = true;
                                set = usize::MAX;
                            }
                            if std::mem::replace(&mut set, 0) != 0 {
                                e.pipeline(&psos[0]);
                            }
                            for (i, t) in tex.iter().enumerate() {
                                e.tex(2 + i, t);
                            }
                            e.draw_instances(Prim::Strip, 4, base + *first as usize, *count as usize);
                        }
                        Op::Flat { first, count, opaque } => {
                            if !bound {
                                bind(e);
                                bound = true;
                                set = usize::MAX;
                            }
                            let k = 1 + *opaque as usize;
                            if std::mem::replace(&mut set, k) != k {
                                e.pipeline(&psos[k]);
                            }
                            e.draw_instances(Prim::Strip, 4, base + *first as usize, *count as usize);
                        }
                        Op::Shader { rect, radii, clip, shader, uniforms, tex, bufs } => {
                            let c = &p.clips[*clip as usize];
                            match shader.pso(f) {
                                Ok(pso) => {
                                    let q = UiQuad { rect: *rect, clip: c.rect, clip_radii: c.radii, radii: *radii };
                                    e.pipeline(&pso);
                                    e.vs(0, &[q]);
                                    e.vs_slice(1, &frame_s);
                                    if uniforms.is_empty() {
                                        e.fs(0, &[0u8; 16])
                                    } else {
                                        e.fs(0, uniforms)
                                    }
                                    e.fs_slice(1, &frame_s);
                                    for (i, b) in bufs.iter().enumerate() {
                                        e.fs_slice(2 + i, &Slice::whole(b));
                                    }
                                    for (i, t) in tex.iter().enumerate() {
                                        e.tex(i, t);
                                    }
                                    e.sampler(0, Samp::Linear);
                                    e.sampler(1, Samp::Nearest);
                                    e.sampler(2, Samp::LinearRepeat);
                                    e.draw(Prim::Strip, 4, 1);
                                }
                                Err(err) => loge!("ui", "custom shader '{}': {err:#}", shader.label),
                            }
                            bound = false;
                        }
                        Op::Hook { rect, clip, f: hook } => {
                            let c = p.clips[*clip as usize].rect;
                            let q = [
                                rect[0].max(c[0]).max(0.0),
                                rect[1].max(c[1]).max(0.0),
                                rect[2].min(c[2]).min(tw as f32),
                                rect[3].min(c[3]).min(th as f32),
                            ];
                            if q[2] > q[0] && q[3] > q[1] {
                                e.scissor(q[0] as u32, q[1] as u32, (q[2] - q[0]) as u32, (q[3] - q[1]) as u32);
                                hook(&mut HookPass { enc: e, rect: *rect, clip: q, format: f, frame });
                                e.scissor(0, 0, tw, th);
                                bound = false;
                            }
                        }
                    }
                }
                base += l.insts.len();
            }
        });
        Ok(())
    }
    /// Offscreen RGBA8 rendering for screenshots and tests: returns tightly packed rows and the GPU time in ms.
    pub fn render_rgba8(&mut self, p: &mut Painter, w: u32, h: u32, o: &FrameOpts) -> Result<(Vec<u8>, f64)> {
        let t = gpu().main.texture_desc(&TexDesc { w, h, fmt: fmt::RGBA8, shared: true, ..Default::default() });
        let mut cmd = gpu().main.cmd("ui.offscreen");
        self.encode(&mut cmd, &t, p, o)?;
        let r = cmd.commit().wait()?;
        Ok((t.read(), r.gpu_ms))
    }
    /// Same without reading pixels back (benchmarks): private target of the given format. Returns CPU ms of encoding and GPU ms.
    pub fn render_discard(&mut self, p: &mut Painter, w: u32, h: u32, f: Fmt, o: &FrameOpts) -> Result<(f64, f64)> {
        let t = gpu().main.texture(w, h, f);
        let t0 = std::time::Instant::now();
        let mut cmd = gpu().main.cmd("ui.bench");
        self.encode(&mut cmd, &t, p, o)?;
        let fence = cmd.commit();
        let cpu = t0.elapsed().as_secs_f64() * 1e3;
        Ok((cpu, fence.wait()?.gpu_ms))
    }
}
