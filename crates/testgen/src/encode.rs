//! Scene-linear image -> exact camera Y'CbCr code values on the GPU.
use crate::engine::*;
use crate::profile::*;
use bytemuck::{Pod, Zeroable};
use pn_base::*;
use pn_color::*;
use pn_gpu::*;

type M3 = [[f32; 4]; 3];
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CamU { to_cam: M3, yuv: M3, off: [f32; 4], scale: [f32; 4], noise: [f32; 4], misc: [f32; 4], sub: [u32; 4], crv: [f32; 4] }

/// Per-clip camera settings on top of the profile.
#[derive(Copy, Clone, Debug)]
pub struct Shoot { pub exposure: f32, pub wb_mired: f32, pub tint: f32, pub iso_gain: f32, pub noise: bool, pub dither: bool, pub seed: u32, /* store the picture turned 90° so that a display-rotation flag is needed */ pub rotate: bool }
impl Default for Shoot { fn default() -> Self { Shoot { exposure: 0.0, wb_mired: 0.0, tint: 0.0, iso_gain: 1.0, noise: true, dither: false, seed: 1, rotate: false } } }
/// Y'CbCr rows for R'G'B'.
fn yuv_rows(matrix: u16) -> M3 {
    let (kr, kb) = match matrix { 6 | 5 => (0.299, 0.114), 9 | 10 => (0.2627, 0.0593), _ => (0.2126, 0.0722) };
    let kg = 1.0 - kr - kb;
    let (a, b) = (2.0 * (1.0 - kb), 2.0 * (1.0 - kr));
    [[kr, kg, kb], [-kr / a, -kg / a, 0.5], [0.5, -kg / b, -kb / b]].map(|r: [f64; 3]| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0])
}
pub struct CodePlanes { pub y: Tex, pub c: Tex }
const LUT_N: usize = 16384;
const LUT_K: f64 = 2000.0;
const LUT_LO: f64 = -0.08;
const LUT_HI: f64 = 80.0;
fn lut_den() -> f64 { 1.0 / (1.0 + LUT_K * (LUT_HI - LUT_LO)).log2() }
pub struct CameraEncoder { lib: Lib, pub profile: Profile, shoot: Shoot, curve: Buf, drt: Tex }
impl CameraEncoder {
    pub fn new(g: &Gfx, profile: Profile, shoot: Shoot) -> Result<CameraEncoder> {
        let cs = profile.color();
        // OETF sampled from the f64 reference on a logarithmic grid
        let curve: Vec<f32> = (0..=LUT_N).map(|i| { let x = LUT_LO + ((i as f64 / LUT_N as f64 / lut_den()).exp2() - 1.0) / LUT_K; cs.tf.encode(x) as f32 }).collect();
        let n = if profile.display() { 49u32 } else { 2 };
        let d = DrtParams::new(Drt::Pounce, Gamut::Rec2020, cs, 100.0);
        let m = (1.0f64 + 400.0 * 100.0).log2();
        let ax: Vec<f64> = (0..n).map(|i| ((i as f64 / (n - 1) as f64 * m).exp2() - 1.0) / 400.0).collect();
        let mut t = Vec::with_capacity((n * n * n) as usize);
        for b in &ax { for gr in &ax { for r in &ax { let v = d.apply([*r, *gr, *b]); t.push([v[0] as f32, v[1] as f32, v[2] as f32, 1.0]) } } }
        Ok(CameraEncoder { lib: gpu().compile("testgen.encode", &crate::engine::shader("encode")?)?, profile, shoot, curve: g.q.buffer_with(&curve), drt: g.q.texture3d([n; 3], &t) })
    }
    fn uniforms(&self, frame: u32, w: u32, h: u32) -> CamU {
        let (p, s) = (&self.profile, &self.shoot);
        let cs = p.color();
        let gain = 2f64.powf(s.exposure as f64);
        let wb = Mat3::diag(gain, gain, gain).mul(&wb_matrix(s.wb_mired as f64, s.tint as f64));
        let display = p.display();
        // noise is specified per 4K pixel; smaller photosites of larger pictures are noisier
        let ns = (w as f32 * h as f32 / 8_294_400.0).sqrt().clamp(0.4, 2.2);
        let to_cam = if display { wb } else { Gamut::Rec2020.to(cs.gamut).mul(&wb) };
        let bits = p.codec.bits();
        let max = ((1u32 << bits) - 1) as f32;
        let sc = (1u32 << (bits - 8)) as f32;
        let (yo, ys, co, c) = if p.full { (0.0, max, (1u32 << (bits - 1)) as f32, max) } else { (16.0 * sc, 219.0 * sc, 128.0 * sc, 224.0 * sc) };
        let container = if bits <= 8 { 1.0 / 255.0 } else { (1u32 << (16 - bits)) as f32 / 65535.0 };
        let (cw, ch) = p.codec.sub();
        CamU {
            to_cam: to_cam.msl(), yuv: yuv_rows(p.matrix), off: [yo, co, co, if s.dither { 0.5 } else { 0.0 }], scale: [ys, c, container, max],
            noise: if s.noise { [p.shot * s.iso_gain * ns * ns, p.read * s.iso_gain.sqrt() * ns, p.chroma_noise, (s.seed % 65536) as f32] } else { [0.0; 4] },
            misc: [p.clip as f32 * 1.0, if display { 1.0 } else { 0.0 }, 0.9, if s.rotate { 1.0 } else { 0.0 }], sub: [cw, ch, bits, frame], crv: [LUT_N as f32, LUT_K as f32, LUT_LO as f32, lut_den() as f32],
        }
    }
    /// Encode into pooled plane textures (blocking).
    pub fn planes(&self, g: &Gfx, src: &Tex, frame: u32) -> Result<CodePlanes> {
        let (cw, ch) = self.profile.codec.sub();
        let (w, h) = if self.shoot.rotate { (src.height(), src.width()) } else { (src.width(), src.height()) };
        let (fy, fc) = if self.profile.codec.bits() <= 8 { (fmt::R8, fmt::RG8) } else { (fmt::R16, fmt::RG16) };
        let o = CodePlanes { y: g.tex(w, h, fy), c: g.tex(w.div_ceil(cw), h.div_ceil(ch), fc) };
        self.run(g, src, &o.y, &o.c, frame)?;
        Ok(o)
    }
    pub fn run(&self, g: &Gfx, src: &Tex, y: &Tex, c: &Tex, frame: u32) -> Result<()> {
        g.run(&self.lib, "to_camera", c.width(), c.height(), |e| { e.tex(0, src); e.tex(1, y); e.tex(2, c); e.data(0, &[self.uniforms(frame, y.width(), y.height())]); e.buf(1, &self.curve); e.tex(3, &self.drt) })?;
        Ok(())
    }
    /// Contiguous semi-planar frame (nv12/p010/p210 layout).
    pub fn bytes(&self, g: &Gfx, src: &Tex, frame: u32) -> Result<Vec<u8>> {
        let p = self.planes(g, src, frame)?;
        let mut v = g.read_bytes(&p.y)?;
        v.extend(g.read_bytes(&p.c)?);
        Ok(v)
    }
    pub fn pix_fmt(&self) -> &'static str { match (self.profile.codec.bits(), self.profile.codec.sub()) { (8, _) => "nv12", (_, (2, 2)) => "p010le", _ => "p210le" } }
}
const _: () = assert!(size_of::<CamU>() == 48 + 48 + 64 + 16 + 16);

#[cfg(test)]
mod tests {
    use super::*;
    /// GPU code values equal the f64 reference (gamut, curve, matrix, range, rounding) for every camera profile.
    #[test]
    fn code_values_match_reference() {
        if !pn_gpu::available() { return }
        let g = Gfx::new(1.0).unwrap();
        // 16 x 16 uniform patches of 8 x 8 pixels: greys over 16 stops plus saturated colours
        let n = 128usize;
        let col = |i: usize, j: usize| -> [f32; 3] {
            let k = j * 16 + i;
            let v = 0.18 * 2f32.powf(-9.0 + 16.0 * (k % 64) as f32 / 63.0);
            match k / 64 { 0 => [v; 3], 1 => [v, v * 0.35, v * 0.12], 2 => [v * 0.2, v, v * 0.4], _ => [v * 0.15, v * 0.3, v] }
        };
        let px: Vec<[f32; 4]> = (0..n * n).map(|q| { let c = col((q % n) / 8, q / n / 8); [c[0], c[1], c[2], 1.0] }).collect();
        let tex = g.q.texture_from(n as u32, n as u32, fmt::RGBA32F, bytemuck::cast_slice(&px));
        for p in profiles() {
            if p.display() { continue }
            let mut q = p.clone();
            q.clip = 1e6; // no sensor shoulder: pure math
            let e = CameraEncoder::new(&g, q, Shoot { noise: false, ..Default::default() }).unwrap();
            let d = e.bytes(&g, &tex, 0).unwrap();
            let [y, cb, cr] = crate::sink::split_codes(&e, &d, n as u32, n as u32);
            let cs = p.color();
            let to = Gamut::Rec2020.to(cs.gamut);
            let (kr, kb) = if p.matrix == 9 { (0.2627, 0.0593) } else { (0.2126, 0.0722) };
            let kg = 1.0 - kr - kb;
            let max = ((1u32 << p.codec.bits()) - 1) as f64;
            let s = (1u32 << (p.codec.bits() - 8)) as f64;
            let (yo, ys, co, cs_) = if p.full { (0.0, max, (1u32 << (p.codec.bits() - 1)) as f64, max) } else { (16.0 * s, 219.0 * s, 128.0 * s, 224.0 * s) };
            let (cw, ch) = p.codec.sub();
            let mut worst = 0f64;
            for j in 0..16 { for i in 0..16 {
                let c = col(i, j).map(|v| v as f64);
                let r = to.apply(c).map(|v| cs.tf.encode(v.min(80.0)));
                let l = kr * r[0] + kg * r[1] + kb * r[2];
                let want = [(yo + ys * l).clamp(0.0, max), (co + cs_ * (r[2] - l) / (2.0 * (1.0 - kb))).clamp(0.0, max), (co + cs_ * (r[0] - l) / (2.0 * (1.0 - kr))).clamp(0.0, max)];
                let yy = y[(j * 8 + 4) * n + i * 8 + 4] as f64;
                let k = ((j * 8 + 4) / ch as usize) * (n / cw as usize) + (i * 8 + 4) / cw as usize;
                for (a, b) in [(yy, want[0]), (cb[k] as f64, want[1]), (cr[k] as f64, want[2])] { worst = worst.max((a - b).abs()) }
            } }
            assert!(worst <= 0.62, "{}: worst code error {worst}", p.id);
        }
    }
    #[test]
    fn white_balance_shift_keeps_luminance() {
        let y = Gamut::Rec2020.luma();
        for m in [-12.0, 8.0] { let n = wb_matrix(m, 0.5).apply([1.0; 3]); assert!((n[0] * y[0] + n[1] * y[1] + n[2] * y[2] - 1.0).abs() < 1e-9); assert!((n[0] > n[2]) == (m > 0.0), "{n:?}") }
    }
}
