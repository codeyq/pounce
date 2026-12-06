//! Recording helpers shared by all effects: shader modules, compute passes, colour conversion of parameters.
use crate::*;
use std::sync::OnceLock;

/// A lazily compiled shader library: colour library + common.metal + `src`.
pub(crate) struct Module {
    label: &'static str,
    src: &'static [&'static str],
    lib: OnceLock<Lib>,
}
impl Module {
    pub const fn new(label: &'static str, src: &'static [&'static str]) -> Module {
        Module { label, src, lib: OnceLock::new() }
    }
    pub fn lib(&self) -> Result<Lib> {
        if let Some(l) = self.lib.get() {
            return Ok(l.clone());
        }
        let l = gpu().compile(
            self.label,
            &format!("{}\n{}\n{}\n{}", pn_color::MSL, compose::BOUND, include_str!("common.metal"), self.src.join("\n")),
        )?;
        Ok(self.lib.get_or_init(|| l).clone())
    }
}
impl Module {
    /// Makes a pipeline that nobody needs yet. `modes` as in `Pass::modes`.
    /// `over`: as `Pass::out` makes it, into a frame that is opaque or not.
    pub fn ahead(&self, kernel: &str, modes: &[i32], over: Option<bool>) -> Result<()> {
        let mut fc: Vec<(u32, Const)> = modes.iter().enumerate().map(|(i, x)| (i as u32, Const::Int(*x))).collect();
        fc.extend(over.map(|x| (OVER, Const::Bool(x))));
        gpu().compute_pipeline(&self.lib()?, kernel, &fc).map(|_| ())
    }
}
/// The function constant of `shown` (common.metal).
const OVER: u32 = 15;

/// How a kernel covers its first output.
#[derive(Copy, Clone)]
pub(crate) enum Grid {
    /// One thread per pixel.
    Pixels,
    /// n×n threadgroups, one thread per pixel (kernels with threadgroup memory).
    Tiles(usize),
    /// One threadgroup of n threads per pixel.
    Groups(usize),
}
/// Encoding of the pictures an effect works on (mirrors `EncU` in common.metal).
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct EncU {
    tf: Tf,
    luma: [f32; 4],
    info: [f32; 4],
    to709: M3,
    from709: M3,
}
impl EncU {
    fn new(s: ColorSpace) -> EncU {
        let l = s.gamut.luma();
        let code = |x: f64| s.tf.encode(x) as f32;
        EncU {
            tf: s.tf.into(),
            luma: [l[0] as f32, l[1] as f32, l[2] as f32, 0.0],
            info: [code(0.18), code(1.0), code(0.0), s.scene_referred() as u8 as f32 + s.tf.other_log() as u8 as f32],
            to709: s.gamut.to(Gamut::Rec709).msl(),
            from709: Gamut::Rec709.to(s.gamut).msl(),
        }
    }
}
/// Recording state of one effect: where passes go, how the picture is encoded, how big a pixel is.
pub(crate) struct Ctx<'a, 'e> {
    pub cmd: &'a mut Cmd,
    pub env: &'a Env<'e>,
    pub space: ColorSpace,
    enc: EncU,
    /// Output pixels per timeline pixel.
    pub k: f32,
    /// Output pixels per pixel of a 1080-line frame ("px@1080").
    pub px: f32,
    /// Clip-local time.
    pub t: Time,
    /// Brightest light the pictures hold, in units of the light of diffuse white: 1 for pictures made for a display.
    pub headroom: f32,
    /// An automatic threshold is this at the most: what was measured of the clip.
    pub found: Option<f32>,
    /// What noise is measured of in the whole picture, for when a part of it is drawn alone (`nr::of_whole`).
    pub whole: Option<u64>,
    /// The frame, when what is recorded is all that it shows, and whether it is opaque: the pass that ends with `Pass::out` writes into it.
    pub frame: Option<(Tex, bool)>,
}
impl<'a, 'e> Ctx<'a, 'e> {
    pub fn new(cmd: &'a mut Cmd, env: &'a Env<'e>, t: Time, space: ColorSpace) -> Self {
        let h = env.plan.opts.h as f32;
        let px = h * env.plan.photo().map_or(1.0, |p| p[1]) / 1080.0;
        Ctx { cmd, env, space, enc: EncU::new(space), k: h / env.plan.seq.height.max(1) as f32, px, t, headroom: 1.0, found: None, whole: None, frame: None }
    }
    /// Work in another encoding from here on.
    pub(super) fn set_space(&mut self, s: ColorSpace) {
        (self.space, self.enc) = (s, EncU::new(s));
        self.headroom = 1.0
    }
    /// How small playback may decode: 1, 2, 4.
    pub fn decode(&self) -> u8 {
        self.env.plan.opts.decode
    }
    pub fn quality(&self) -> Quality {
        self.env.plan.opts.quality
    }
    pub fn size(&self) -> (u32, u32) {
        (self.env.plan.opts.w, self.env.plan.opts.h)
    }
    pub fn tex(&self, w: u32, h: u32, f: Fmt) -> Tex {
        self.env.q.texture(w, h, f)
    }
    pub fn pass<'c>(&'c mut self, m: &'static Module, kernel: &'static str) -> Pass<'c, 'a, 'e> {
        Pass { c: self, m, kernel, fc: vec![], ins: vec![], u: vec![0; 16], data: vec![], bufs: vec![], grid: Grid::Pixels }
    }
    /// A kernel of somebody else (textures and uniforms as of `pass`), over bands of its output. The row that a band begins with is in `u[1].w`. `work`: what all of it
    /// takes; no command has more than `most` of that, and what one band is beyond it.
    #[allow(clippy::too_many_arguments)]
    pub fn plain(&mut self, label: &str, pso: &ComputePso, out: &Tex, ins: &[Tex], u: &mut [[f32; 4]], bands: u32, work: f64, most: f64) {
        let (w, h, enc) = (out.width() as usize, out.height() as usize, self.enc);
        let tall = h.div_ceil(bands.max(1) as usize).max(1);
        for y in (0..h).step_by(tall) {
            u[1][3] = y as f32;
            self.cmd.compute(label, |e| {
                e.pipeline(pso);
                e.tex(0, out);
                for (i, t) in ins.iter().enumerate() {
                    e.tex(4 + i, t)
                }
                e.data(0, u);
                e.data(1, &[enc]);
                e.dispatch(w, tall.min(h - y));
            });
            self.cmd.did(work * tall.min(h - y) as f64 / h as f64, most)
        }
        self.profile(label, w, h);
    }
    /// Kernels that do not need each other's results run beside each other (`Cmd::overlap`): encode what is independent side by side.
    pub fn overlap<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = self.cmd.overlap(true);
        let r = f(self);
        self.cmd.overlap(was);
        r
    }
    /// With POUNCE_FX_PROFILE set every pass is submitted alone and its GPU time printed.
    fn profile(&mut self, name: &str, w: usize, h: usize) {
        static ON: OnceLock<bool> = OnceLock::new();
        if !*ON.get_or_init(|| std::env::var_os("POUNCE_FX_PROFILE").is_some()) {
            return;
        }
        let cmd = std::mem::replace(self.cmd, self.env.q.cmd("profile"));
        if let Ok(t) = cmd.commit().wait() {
            eprintln!("PROFILE {name} {w}x{h} {:.3} ms", t.gpu_ms)
        }
    }
    /// The light of "bright" in these pictures: what 1 is in a picture for a display. Light that is far above diffuse white is bright in the same way.
    /// For S-Log3 about two and a half stops over white, for pictures of a display white itself.
    pub fn white(&self) -> f32 {
        crate::automatic::white(self.headroom)
    }
    /// Swatch colour (sRGB-encoded) -> linear light in the working gamut, straight alpha.
    pub fn linear_color(&self, c: [f32; 4]) -> [f32; 4] {
        let l = Gamut::Rec709.to(self.space.gamut).apply([0, 1, 2].map(|i| Transfer::Srgb.decode(c[i] as f64)));
        [l[0] as f32, l[1] as f32, l[2] as f32, c[3]]
    }
    /// Swatch colour -> code values of the working space, straight alpha.
    pub fn code_color(&self, c: [f32; 4]) -> [f32; 4] {
        let l = self.linear_color(c);
        let code = |x: f32| self.space.tf.encode(x as f64) as f32;
        [code(l[0]), code(l[1]), code(l[2]), l[3]]
    }
    /// Index of the timeline frame showing at the clip-local time (animated effects are functions of this or of `secs`).
    pub fn frame_index(&self) -> i64 {
        self.env.plan.seq.rate.to_frame_round(self.t)
    }
    pub fn secs(&self) -> f32 {
        self.t.secs() as f32
    }
}
/// One compute pass. Outputs bind from texture 0, inputs from texture 4; uniforms at buffer 0, `EncU` at buffer 1, `data` at buffer 2,
/// buffers from 3.
#[must_use]
pub(crate) struct Pass<'c, 'a, 'e> {
    c: &'c mut Ctx<'a, 'e>,
    m: &'static Module,
    kernel: &'static str,
    fc: Vec<(u32, Const)>,
    ins: Vec<Tex>,
    u: Vec<u8>,
    data: Vec<u8>,
    bufs: Vec<Buf>,
    grid: Grid,
}
impl Pass<'_, '_, '_> {
    pub fn consts(mut self, fc: &[(u32, Const)]) -> Self {
        self.fc = fc.to_vec();
        self
    }
    /// Integer function constants 0, 1, 2, ...
    pub fn modes(mut self, v: &[i32]) -> Self {
        self.fc = v.iter().enumerate().map(|(i, x)| (i as u32, Const::Int(*x))).collect();
        self
    }
    pub fn ins(mut self, t: &[&Tex]) -> Self {
        self.ins = t.iter().map(|t| (*t).clone()).collect();
        self
    }
    /// Parameters: rows of four floats (typed, so that literals cannot become f64).
    pub fn u(self, u: &[[f32; 4]]) -> Self {
        self.params(u)
    }
    /// Parameters as a struct.
    pub fn params<T: bytemuck::Pod>(mut self, u: &[T]) -> Self {
        self.u = bytemuck::cast_slice(u).to_vec();
        self
    }
    pub fn data<T: bytemuck::Pod>(mut self, d: &[T]) -> Self {
        self.data = bytemuck::cast_slice(d).to_vec();
        self
    }
    pub fn bufs(mut self, b: &[&Buf]) -> Self {
        self.bufs = b.iter().map(|b| (*b).clone()).collect();
        self
    }
    pub fn grid(mut self, g: Grid) -> Self {
        self.grid = g;
        self
    }
    /// Runs into existing textures; covers the first one.
    pub fn into(self, outs: &[&Tex]) -> Result<()> {
        let (w, h) = (outs[0].width() as usize, outs[0].height() as usize);
        self.dispatch(outs, w, h)
    }
    /// Runs into a new texture.
    pub fn at(self, w: u32, h: u32, f: Fmt) -> Result<Tex> {
        self.c.cmd.room();
        let out = self.c.tex(w, h, f);
        self.into(&[&out])?;
        Ok(out)
    }
    /// Runs into a new texture of the same size and format.
    pub fn like(self, t: &Tex) -> Result<Tex> {
        self.at(t.width(), t.height(), t.format())
    }
    /// Not the last pass of a picture, by a kernel that can be (the same pipeline as `out` has without a frame).
    pub fn within(mut self) -> Self {
        self.fc.push((OVER, Const::Bool(false)));
        self
    }
    /// The last pass of a picture: into the frame itself where there is nothing else in it (`Ctx::frame`), otherwise as `like`. For kernels that write
    /// `shown` (common.metal).
    pub fn out(mut self, t: &Tex) -> Result<Tex> {
        let Some((frame, opaque)) = self.c.frame.take() else {
            return self.within().like(t);
        };
        self.fc.push((OVER, Const::Bool(opaque)));
        self.into(&[&frame])?;
        Ok(frame)
    }
    /// Runs over a w×h grid (kernels that only write buffers).
    pub fn dispatch(self, outs: &[&Tex], w: usize, h: usize) -> Result<()> {
        let pso = gpu().compute_pipeline(&self.m.lib()?, self.kernel, &self.fc)?;
        let enc = self.c.enc;
        self.c.cmd.compute(self.kernel, |e| {
            e.pipeline(&pso);
            for (i, t) in outs.iter().enumerate() {
                e.tex(i, t)
            }
            for (i, t) in self.ins.iter().enumerate() {
                e.tex(4 + i, t)
            }
            e.data(0, &self.u);
            e.data(1, &[enc]);
            if !self.data.is_empty() {
                e.data(2, &self.data)
            }
            for (i, b) in self.bufs.iter().enumerate() {
                e.buf(3 + i, b)
            }
            match self.grid {
                Grid::Pixels => e.dispatch(w, h),
                Grid::Tiles(n) => e.dispatch_groups(w.div_ceil(n), h.div_ceil(n), n, n),
                Grid::Groups(n) => e.dispatch_groups(w, h, n, 1),
            }
        });
        self.c.profile(self.kernel, w, h);
        Ok(())
    }
}
/// Parameters of an effect, transition or generator at a moment in time.
pub(crate) struct P<'a> {
    s: &'static ParamSchema,
    set: &'a ParamSet,
    t: Time,
}
impl<'a> P<'a> {
    pub fn new(s: &'static ParamSchema, set: &'a ParamSet, t: Time) -> P<'a> {
        P { s, set, t }
    }
    pub fn v(&self, id: &str) -> [f32; 4] {
        match self.s.find(id) {
            Some(i) => self.set.get(self.s, i, self.t),
            None => {
                debug_assert!(false, "{} has no parameter '{id}'", self.s.id);
                [0.0; 4]
            }
        }
    }
    pub fn time(&self) -> Time {
        self.t
    }
    /// The same parameters at another moment.
    pub fn at(&self, t: Time) -> P<'a> {
        P { t, ..*self }
    }
    /// It has keyframes.
    pub fn moves(&self, id: &str) -> bool {
        self.set.animated(id)
    }
    /// The values of the keyframes around the moment, when there are two that it lies between.
    pub fn around(&self, id: &str) -> Option<[[f32; 4]; 2]> {
        let keys = self.set.keys(id)?;
        let on: Vec<_> = keys.iter().filter(|k| !k.off).collect();
        let k = on.iter().rposition(|k| k.t <= self.t)?;
        Some([on[k].v, on.get(k + 1)?.v])
    }
    pub fn has(&self, id: &str) -> bool {
        self.s.find(id).is_some()
    }
    pub fn f(&self, id: &str) -> f32 {
        self.v(id)[0]
    }
    pub fn pct(&self, id: &str) -> f32 {
        self.f(id) / 100.0
    }
    pub fn i(&self, id: &str) -> i32 {
        self.f(id).round() as i32
    }
    pub fn on(&self, id: &str) -> bool {
        self.f(id) > 0.5
    }
    /// Degrees -> radians.
    pub fn rad(&self, id: &str) -> f32 {
        self.f(id).to_radians()
    }
    /// The parameter has its default value (a value that equals the default is not stored; one that is switched off counts as default).
    pub fn auto(&self, id: &str) -> bool {
        self.set.is_default(id) || self.set.is_off(id)
    }
    pub fn text(&self, id: &str) -> &'a str {
        self.set.text(id)
    }
}
