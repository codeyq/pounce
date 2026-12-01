//! Offline GPU renderer: shader assembly, shared assets, tiled progressive rendering, lens post and read-back.
use crate::math::*;
use bytemuck::{Pod, Zeroable};
use parking_lot::Mutex;
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const KEYS: usize = 5;
pub const PARAMS: usize = 32;
/// Mirrors FrameU in common.metal.
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct FrameU { pub res: [f32; 4], pub tile: [u32; 4], pub time: [f32; 4], pub misc: [f32; 4], pub cam: [[f32; 4]; KEYS * 4], pub p: [[f32; 4]; PARAMS] }

macro_rules! shaders { ($($n:literal),* $(,)?) => { &[$(($n, include_str!(concat!("shaders/", $n, ".metal")))),*] } }
const SHADERS: &[(&str, &str)] = shaders!["common", "integrator", "util", "encode", "atmos", "terrain", "ocean", "clouds", "bvh", "sdf",
    "landscape", "s_chart", "s_ocean", "s_alpine", "night", "s_night", "s_ridge", "s_dunes", "foliage", "s_desert", "s_city", "s_highway", "s_still", "s_portrait", "s_forest", "s_terrace", "s_fall"];
pub(crate) fn shader(name: &str) -> Result<String> {
    // PN_TESTGEN_SHADERS=dir reads sources from disk (shader development without rebuilding)
    if let Ok(d) = std::env::var("PN_TESTGEN_SHADERS") { if let Ok(s) = std::fs::read_to_string(std::path::Path::new(&d).join(format!("{name}.metal"))) { return Ok(s) } }
    SHADERS.iter().find(|s| s.0 == name).map(|s| s.1.to_string()).with_context(|| format!("no shader '{name}'"))
}

/// Camera state at one instant. Focal length is full-frame equivalent; fstop 0 = pinhole.
#[derive(Copy, Clone, Debug)]
pub struct Pose { pub pos: V3, pub fwd: V3, pub up: V3, pub focal: f32, pub fstop: f32, pub focus: f32 }
impl Pose {
    pub fn look(pos: V3, at: V3, focal: f32) -> Pose { Pose { pos, fwd: norm(sub(at, pos)), up: [0., 1., 0.], focal, fstop: 0.0, focus: 10.0 } }
    pub fn dof(mut self, fstop: f32, focus: f32) -> Pose { self.fstop = fstop; self.focus = focus; self }
    /// Rotate by small angles in degrees: yaw right, pitch up, roll clockwise.
    pub fn rotate(mut self, yaw: f32, pitch: f32, roll: f32) -> Pose {
        let right = norm(cross(self.fwd, self.up));
        let up = cross(right, self.fwd);
        self.fwd = norm(rot_axis(self.fwd, up, -yaw.to_radians()));
        let right = norm(cross(self.fwd, up));
        self.fwd = norm(rot_axis(self.fwd, right, pitch.to_radians()));
        self.up = rot_axis(cross(right, self.fwd), self.fwd, roll.to_radians());
        self
    }
    pub fn shift(mut self, right: f32, up: f32, fwd: f32) -> Pose {
        let r = norm(cross(self.fwd, self.up));
        let u = cross(r, self.fwd);
        self.pos = add(self.pos, add(add(mul(r, right), mul(u, up)), mul(self.fwd, fwd)));
        self
    }
    /// Hand-held sway: `deg` rotation amplitude, `m` translation amplitude.
    pub fn handheld(self, t: f32, deg: f32, m: f32, seed: u32) -> Pose {
        let w = |k: u32, f: f32| wobble_fbm(t * f + k as f32 * 37.7, seed.wrapping_add(k * 7919));
        self.shift(w(3, 0.55) * m, w(4, 0.7) * m, w(5, 0.45) * m).rotate(w(0, 0.8) * deg, w(1, 0.95) * deg, w(2, 0.5) * deg * 0.5)
    }
    /// Stabilised gimbal residue.
    pub fn gimbal(self, t: f32, seed: u32) -> Pose { self.handheld(t * 0.6, 0.12, 0.004, seed) }
    /// Drone: slow drift plus a faint wind buffet.
    pub fn drone(self, t: f32, seed: u32) -> Pose {
        let w = |k: u32, f: f32| wobble(t * f + k as f32 * 13.7, seed.wrapping_add(k * 104_729));
        self.shift(w(3, 0.3) * 0.12, w(4, 0.25) * 0.10, 0.0).rotate(w(0, 0.35) * 0.10, w(1, 0.4) * 0.06, w(2, 0.3) * 0.12)
    }
    /// Normalised screen position (0..1, y down) of a world point.
    pub fn project(&self, p: V3, w: u32, h: u32) -> [f32; 2] {
        let k = self.key(w, h);
        let d = sub(p, self.pos);
        let (x, y, z) = (dot(d, [k[1][0], k[1][1], k[1][2]]), dot(d, [k[2][0], k[2][1], k[2][2]]), dot(d, [k[3][0], k[3][1], k[3][2]]));
        [0.5 + 0.5 * x / z / k[1][3], 0.5 - 0.5 * y / z / k[3][3]]
    }
    fn basis(&self) -> (V3, V3, V3) { let f = norm(self.fwd); let r = norm(cross(f, self.up)); (r, cross(r, f), f) }
    fn key(&self, w: u32, h: u32) -> [[f32; 4]; 4] {
        let (r, u, f) = self.basis();
        let long = 18.0 / self.focal;
        let (tx, ty) = if w >= h { (long, long * h as f32 / w as f32) } else { (long * w as f32 / h as f32, long) };
        let ap = if self.fstop > 0.0 { self.focal * 1e-3 / (2.0 * self.fstop) } else { 0.0 };
        [[self.pos[0], self.pos[1], self.pos[2], self.focus], [r[0], r[1], r[2], tx], [u[0], u[1], u[2], ap], [f[0], f[1], f[2], ty]]
    }
}

/// Tuning hook: PN_TW="name=a,b,c,d;..." overrides a parameter vector at run time ('_' keeps a component).
pub fn tw(name: &str, d: [f32; 4]) -> [f32; 4] {
    static V: OnceLock<HashMap<String, Vec<Option<f32>>>> = OnceLock::new();
    let m = V.get_or_init(|| std::env::var("PN_TW").unwrap_or_default().split(';').filter_map(|s| s.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.split(',').map(|x| x.trim().parse().ok()).collect())).collect());
    match m.get(name) { None => d, Some(v) => std::array::from_fn(|i| v.get(i).copied().flatten().unwrap_or(d[i])) }
}
/// Camera override for look development: PN_CAM="x,y,z,azimuth,elevation,focal[,fstop,focus]".
fn cam_override() -> Option<Pose> {
    let v: Vec<f32> = std::env::var("PN_CAM").ok()?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (v.len() >= 6).then(|| { let pos = [v[0], v[1], v[2]]; Pose::look(pos, add(pos, dir_deg(v[3], v[4])), v[5]).dof(*v.get(6).unwrap_or(&0.0), *v.get(7).unwrap_or(&10.0)) })
}
/// What a scene hands to the integrator for one frame: parameters (U.p), textures from slot 1, buffers from slot 1.
#[derive(Default)]
pub struct Frame { pub params: Vec<[f32; 4]>, pub tex: Vec<Tex>, pub buf: Vec<Buf> }
pub trait Scene: Send {
    /// Shader parts placed between `common` and `integrator`.
    fn shaders(&self) -> &'static [&'static str];
    /// Static assets (heightmaps, LUTs...), called once before the first frame.
    fn prepare(&mut self, _g: &Gfx) -> Result<()> { Ok(()) }
    /// Per-frame passes and parameters at time t (seconds since clip start, shutter opening).
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame>;
    /// Optional pass on the finished linear image (analytic bokeh, lights).
    fn finish(&mut self, _g: &Gfx, img: Tex, _u: &FrameU, _f: &Frame) -> Result<Tex> { Ok(img) }
    fn pose(&self, t: f32, dur: f32) -> Pose;
    fn spp(&self) -> u32 { 16 }
}
#[derive(Copy, Clone, Debug)]
pub struct RenderOpts { pub w: u32, pub h: u32, pub spp: u32, pub dur: f32, pub shutter: f32, pub seed: u32, pub clamp: f32, pub cat_eye: f32, pub filter: f32, pub hdr32: bool }
impl Default for RenderOpts { fn default() -> Self { RenderOpts { w: 1280, h: 720, spp: 8, dur: 8.0, shutter: 1.0 / 120.0, seed: 1, clamp: 4000.0, cat_eye: 0.35, filter: 0.9, hdr32: false } } }
#[derive(Copy, Clone, Debug)]
pub struct LensOpts { pub bloom: f32, pub ca: f32, pub vignette: f32, pub gain: f32, pub wb: [f32; 3] }
impl Default for LensOpts { fn default() -> Self { LensOpts { bloom: 0.02, ca: 0.6, vignette: 0.10, gain: 1.0, wb: [1.0; 3] } } }

/// Camera keys and parameters for one frame.
pub fn uniforms(pose: &dyn Fn(f32) -> Pose, t: f32, o: &RenderOpts, params: &[[f32; 4]]) -> Result<FrameU> {
    let mut u: FrameU = Zeroable::zeroed();
    u.res = [o.w as f32, o.h as f32, 1.0 / o.w as f32, 1.0 / o.h as f32];
    u.time = [t, o.shutter, 0.0, o.dur];
    let cam = cam_override();
    for k in 0..KEYS {
        let m = cam.unwrap_or_else(|| pose(t + o.shutter * k as f32 / (KEYS - 1) as f32)).key(o.w, o.h);
        u.cam[k * 4..k * 4 + 4].copy_from_slice(&m);
        if k == 0 { u.misc = [o.cat_eye, o.clamp, o.filter, 2.0 * m[1][3] / o.w as f32] }
    }
    ensure!(params.len() <= PARAMS, "too many scene parameters");
    u.p[..params.len()].copy_from_slice(params);
    Ok(u)
}
pub struct Gfx { pub q: &'static Queue, duty: f32, util: Lib, n2: OnceLock<Tex>, n3: OnceLock<Tex>, libs: Mutex<HashMap<u64, Lib>> }
impl Gfx {
    /// `duty`: fraction of wall time the GPU may be kept busy (1 = flat out).
    pub fn new(duty: f32) -> Result<Gfx> {
        let util = gpu().compile("testgen.util", &format!("{}\n{}", shader("common")?, shader("util")?))?;
        Ok(Gfx { q: &gpu().background, duty: duty.clamp(0.05, 1.0), util, n2: OnceLock::new(), n3: OnceLock::new(), libs: Mutex::default() })
    }
    /// Library made of `common` plus the given parts.
    pub fn lib(&self, parts: &[&str], tail: &[&str]) -> Result<Lib> {
        let mut s = shader("common")?;
        for p in parts.iter().chain(tail) { s.push('\n'); s.push_str(&shader(p)?) }
        let h = hash64(s.as_bytes(), 1);
        if let Some(l) = self.libs.lock().get(&h) { return Ok(l.clone()) }
        let l = gpu().compile(&format!("testgen.{}", parts.last().unwrap_or(&"lib")), &s)?;
        self.libs.lock().insert(h, l.clone());
        Ok(l)
    }
    pub fn util(&self) -> &Lib { &self.util }
    /// Run one compute dispatch and wait.
    pub fn run(&self, lib: &Lib, name: &str, w: u32, h: u32, f: impl FnOnce(&mut ComputeEnc)) -> Result<f64> {
        let pso = gpu().compute_pipeline(lib, name, &[])?;
        let mut cmd = self.q.cmd(name);
        cmd.compute(name, |e| { e.pipeline(&pso); e.sampler(0, Samp::Linear); f(e); e.dispatch(w as usize, h as usize) });
        let t = cmd.commit().wait()?;
        self.rest(t.gpu_ms);
        Ok(t.gpu_ms)
    }
    fn rest(&self, gpu_ms: f64) { if self.duty < 0.999 { std::thread::sleep(std::time::Duration::from_secs_f64(gpu_ms * 1e-3 * (1.0 / self.duty as f64 - 1.0))) } }
    pub fn tex(&self, w: u32, h: u32, f: Fmt) -> Tex { self.q.texture(w, h, f) }
    pub fn tex_mips(&self, w: u32, h: u32, f: Fmt) -> Tex { self.q.texture_desc(&TexDesc { w, h, fmt: f, mips: true, ..Default::default() }) }
    /// Tiling 1024² noise with mips: gradient A, gradient B, worley F1, F2-F1 (64 cells).
    pub fn noise2(&self) -> Result<Tex> {
        if let Some(t) = self.n2.get() { return Ok(t.clone()) }
        let t = self.tex_mips(1024, 1024, fmt::RGBA16F);
        self.run(&self.util, "gen_noise2", 1024, 1024, |e| e.tex(0, &t))?;
        let mut c = self.q.cmd("mips");
        c.mipmaps(&t);
        c.commit().wait()?;
        Ok(self.n2.get_or_init(|| t).clone())
    }
    pub fn noise3_raw(&self) -> Result<Vec<[f32; 4]>> {
        let n = 128u32;
        let b = self.q.buffer((n * n * n) as usize * 16);
        self.run(&self.util, "gen_noise3", n, n * n, |e| { e.buf(0, &b); e.data(1, &[[n, 0, 0, 0]]) })?;
        Ok(b.read::<[f32; 4]>(0, (n * n * n) as usize))
    }
    /// Tiling 128³ cloud noise.
    pub fn noise3(&self) -> Result<Tex> {
        if let Some(t) = self.n3.get() { return Ok(t.clone()) }
        let t = self.q.texture3d([128; 3], &self.noise3_raw()?);
        Ok(self.n3.get_or_init(|| t).clone())
    }
    pub fn texture_f32(&self, w: u32, h: u32, d: &[f32]) -> Tex { self.q.texture_from(w, h, fmt::R32F, bytemuck::cast_slice(d)) }
    /// Mip-mapped R32F copy of CPU data.
    pub fn texture_f32_mips(&self, w: u32, h: u32, d: &[f32]) -> Result<Tex> {
        let t = self.q.texture_desc(&TexDesc { w, h, fmt: fmt::R32F, mips: true, shared: true, ..Default::default() });
        t.upload(0, 0, w, h, bytemuck::cast_slice(d));
        let mut c = self.q.cmd("mips");
        c.mipmaps(&t);
        c.commit().wait()?;
        Ok(t)
    }
    pub fn mipmap(&self, t: &Tex) -> Result<()> { let mut c = self.q.cmd("mips"); c.mipmaps(t); c.commit().wait()?; Ok(()) }

    /// Scene-linear radiance (Rec.2020) of one frame. Returns the image and the GPU time in ms.
    pub fn render(&self, sc: &mut dyn Scene, t: f32, o: &RenderOpts) -> Result<(Tex, f64)> {
        autorelease(|| {
            let f = sc.frame(self, t, o)?;
            let lib = self.lib(sc.shaders(), &["integrator"])?;
            let pso = gpu().compute_pipeline(&lib, "render", &[])?;
            let out = self.tex(o.w, o.h, if o.hdr32 { fmt::RGBA32F } else { fmt::RGBA16F });
            let mut u = uniforms(&|t| sc.pose(t, o.dur), t, o, &f.params)?;
            let frame_seed = (t * 1000.0).round() as i64 as u32;
            let (mut y, mut rows, mut total) = (0u32, (o.h / 24).max(8), 0.0);
            while y < o.h {
                let n = rows.min(o.h - y);
                u.tile = [0, y, o.spp, hash64(&frame_seed.to_le_bytes(), o.seed as u64) as u32];
                let mut cmd = self.q.cmd("testgen.render");
                cmd.compute("render", |e| {
                    e.pipeline(&pso);
                    e.tex(0, &out);
                    e.data(0, &[u]);
                    for (i, t) in f.tex.iter().enumerate() { e.tex(1 + i, t) }
                    for (i, b) in f.buf.iter().enumerate() { e.buf(1 + i, b) }
                    e.dispatch(o.w as usize, n as usize);
                });
                let g = cmd.commit().wait()?;
                total += g.gpu_ms;
                self.rest(g.gpu_ms);
                y += n;
                // keep every command buffer near 30 ms so that the machine stays responsive
                let k = (30.0 / g.gpu_ms.max(0.5)).clamp(0.4, 2.0);
                rows = ((n as f64 * k) as u32 / 8 * 8).clamp(8, o.h);
            }
            let out = sc.finish(self, out, &u, &f)?;
            Ok((out, total))
        })
    }
    /// Lens model: veiling glare/bloom, lateral colour, vignette, exposure and white-balance gain.
    pub fn lens(&self, src: &Tex, l: &LensOpts) -> Result<Tex> {
        autorelease(|| {
            let (dn, up, ln) = (gpu().compute_pipeline(&self.util, "down2", &[])?, gpu().compute_pipeline(&self.util, "up2", &[])?, gpu().compute_pipeline(&self.util, "lens", &[])?);
            let mut cmd = self.q.cmd("testgen.lens");
            let mut lv = vec![];
            let (mut w, mut h, mut cur) = (src.width(), src.height(), src.clone());
            while lv.len() < 8 && w.min(h) > 8 {
                (w, h) = (w.div_ceil(2), h.div_ceil(2));
                let t = self.tex(w, h, fmt::RGBA16F);
                cmd.compute("down", |e| { e.pipeline(&dn); e.tex(0, &cur); e.tex(1, &t); e.dispatch(w as usize, h as usize) });
                cur = t.clone();
                lv.push(t);
            }
            let mut lo = lv.pop().context("image too small")?;
            while let Some(hi) = lv.pop() {
                let t = self.tex(hi.width(), hi.height(), fmt::RGBA16F);
                cmd.compute("up", |e| { e.pipeline(&up); e.tex(0, &lo); e.tex(1, &hi); e.tex(2, &t); e.data(0, &[[0.62f32, 0., 0., 0.]]); e.dispatch(t.width() as usize, t.height() as usize) });
                lo = t;
            }
            let out = self.tex(src.width(), src.height(), src.format());
            cmd.compute("lens", |e| { e.pipeline(&ln); e.tex(0, src); e.tex(1, &lo); e.tex(2, &out); e.data(0, &[[l.bloom, l.ca, l.vignette, l.gain], [l.wb[0], l.wb[1], l.wb[2], 1.0]]); e.dispatch(out.width() as usize, out.height() as usize) });
            let t = cmd.commit().wait()?;
            self.rest(t.gpu_ms);
            Ok(out)
        })
    }
    pub fn read(&self, t: &Tex) -> Result<Vec<[f32; 4]>> {
        let n = (t.width() * t.height()) as usize;
        let b = self.q.buffer(n * bytes_per_pixel(t.format()));
        let mut c = self.q.cmd("read");
        c.copy_to_buffer(t, &b);
        c.commit().wait()?;
        Ok(match t.format() {
            Fmt::RGBA16Float => b.read::<[half::f16; 4]>(0, n).into_iter().map(|p| p.map(|x| x.to_f32())).collect(),
            Fmt::RGBA32Float => b.read(0, n),
            Fmt::R32Float => b.read::<f32>(0, n).into_iter().map(|x| [x, x, x, 1.0]).collect(),
            f => bail!("cannot read {f:?}"),
        })
    }
    pub fn read_bytes(&self, t: &Tex) -> Result<Vec<u8>> {
        let n = t.width() as usize * t.height() as usize * bytes_per_pixel(t.format());
        let b = self.q.buffer(n);
        let mut c = self.q.cmd("read");
        c.copy_to_buffer(t, &b);
        c.commit().wait()?;
        Ok(b.read(0, n))
    }
}

/// Linear Rec.2020 -> Rec.709 8-bit through the product's display rendering transform, box-downsampled to `w` pixels wide.
pub fn tonemap(px: &[[f32; 4]], sw: u32, sh: u32, w: u32, ev: f32) -> (u32, u32, Vec<[u8; 3]>) {
    let w = w.min(sw);
    let h = (sh as u64 * w as u64 / sw as u64).max(1) as u32;
    let d = DrtParams::new(Drt::Pounce, Gamut::Rec2020, space("rec709"), 100.0);
    let g = 2f32.powf(ev);
    // filter on tone-mapped-ish values to avoid firefly halos in previews, as a camera would see them
    let out: Vec<[u8; 3]> = (0..h).into_par_iter().flat_map_iter(|y| {
        let d = &d;
        (0..w).map(move |x| {
            let (x0, x1) = ((x as u64 * sw as u64 / w as u64) as u32, ((x as u64 + 1) * sw as u64 / w as u64) as u32);
            let (y0, y1) = ((y as u64 * sh as u64 / h as u64) as u32, ((y as u64 + 1) * sh as u64 / h as u64) as u32);
            let mut s = [0f64; 3];
            let mut n = 0.0;
            for j in y0..y1.max(y0 + 1) { for i in x0..x1.max(x0 + 1) { let p = px[(j * sw + i) as usize]; for k in 0..3 { s[k] += (p[k] * g).min(400.0) as f64 } n += 1.0 } }
            let v = d.apply(s.map(|v| v / n));
            // triangular dither keeps 8-bit previews free of banding
            let r = ((hash_f(x as i32, y as i32, 1) + hash_f(x as i32, y as i32, 2)) - 1.0) as f64 * 0.5;
            v.map(|c| (c * 255.0 + 0.5 + r).clamp(0.0, 255.0) as u8)
        })
    }).collect();
    (w, h, out)
}
