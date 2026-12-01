//! Tessendorf ocean: JONSWAP spectrum on the CPU, evolution + FFT on the GPU.
use crate::engine::*;
use crate::math::*;
use pn_base::*;
use pn_gpu::*;

pub const N: usize = 512;
#[derive(Copy, Clone, Debug)]
pub struct Sea { pub wind: f32, pub fetch: f32, pub dir_deg: f32, pub swell: f32, pub swell_len: f32, pub swell_dir_deg: f32, pub depth: f32, pub chop: f32, pub foam: f32, pub patches: [f32; 3] }
impl Default for Sea { fn default() -> Self { Sea { wind: 9.0, fetch: 120e3, dir_deg: 0.0, swell: 0.6, swell_len: 90.0, swell_dir_deg: 25.0, depth: 200.0, chop: 1.0, foam: 0.55, patches: [480.0, 61.0, 7.7] } } }
pub struct OceanSim { sea: Sea, h0: Buf, work: Buf, pub disp: Vec<Tex>, pub slope: Vec<Tex>, pub mom: Vec<Tex>, foam: Vec<[Tex; 2]>, cur: usize, last: f32 }
impl OceanSim {
    pub fn new(g: &Gfx, sea: Sea, seed: u32) -> Result<OceanSim> {
        let grav = 9.81f32;
        let (u, f) = (sea.wind, sea.fetch);
        let wp = 22.0 * (grav * grav / (u * f)).powf(1.0 / 3.0);
        let alpha = 0.076 * (u * u / (f * grav)).powf(0.22);
        // directional wave-number spectrum, variance density per dkx dkz
        let spectrum = |kx: f32, kz: f32| -> f32 {
            let k = kx.hypot(kz);
            if k < 1e-5 { return 0.0 }
            let w = (grav * k).sqrt();
            let dw = 0.5 * (grav / k).sqrt();
            let th = kx.atan2(kz);
            let s = |om: f32, wp: f32, gamma: f32, alpha: f32| { let sig = if om <= wp { 0.07 } else { 0.09 }; let r = (-(om - wp).powi(2) / (2.0 * sig * sig * wp * wp)).exp(); alpha * grav * grav / om.powi(5) * (-1.25 * (wp / om).powi(4)).exp() * gamma.powf(r) };
            // Hasselmann-like spreading cos^2s(theta/2), normalised numerically
            let spread = |th: f32, dir: f32, s: f32| { let d = th - dir.to_radians(); let c = (d * 0.5).cos().abs().max(1e-4); let norm = 0.5 / std::f32::consts::PI.sqrt() * (ln_gamma(s + 1.0) - ln_gamma(s + 0.5)).exp(); norm * c.powf(2.0 * s) };
            let x = w / wp;
            let sp = if x < 1.0 { 9.77 * x.powf(4.06) } else { 9.77 * x.powf(-2.34) }.clamp(0.6, 30.0);
            let mut e = s(w, wp, 3.3, alpha) * spread(th, sea.dir_deg, sp);
            if sea.swell > 0.0 {
                let ws = (grav * std::f32::consts::TAU / sea.swell_len).sqrt();
                let m0 = (sea.swell / 4.0).powi(2); // significant height -> variance
                let g = (-((w - ws) / (0.10 * ws)).powi(2)).exp() / (0.10 * ws * std::f32::consts::PI.sqrt());
                e += m0 * g * spread(th, sea.swell_dir_deg, 24.0);
            }
            // capillary damping
            e *= (-(k * 0.004).powi(2)).exp();
            e * dw / k
        };
        let mut h0 = vec![[0f32; 4]; 3 * N * N];
        let mut cut = [0.0f32, 0.0, 0.0, 1e9];
        for i in 1..3 { cut[i] = std::f32::consts::TAU / sea.patches[i] * 6.0 }
        for c in 0..3 {
            let l = sea.patches[c];
            let dk = std::f32::consts::TAU / l;
            let mut rng = Rng::new(seed as u64 * 977 + c as u64);
            let mut a = vec![[0f32; 2]; N * N];
            for j in 0..N { for i in 0..N {
                let (ni, nj) = (if i < N / 2 { i as i32 } else { i as i32 - N as i32 }, if j < N / 2 { j as i32 } else { j as i32 - N as i32 });
                let (kx, kz) = (ni as f32 * dk, nj as f32 * dk);
                let (g1, g2) = (rng.gauss(), rng.gauss());
                let k = kx.hypot(kz);
                if k < cut[c] || k >= cut[c + 1] || k < 1e-6 || ni == -(N as i32) / 2 || nj == -(N as i32) / 2 { continue }
                let s = 0.5 * spectrum(kx, kz).max(0.0).sqrt() * dk;
                a[j * N + i] = [g1 * s, g2 * s];
            } }
            for j in 0..N { for i in 0..N {
                let m = a[((N - j) % N) * N + (N - i) % N];
                let v = a[j * N + i];
                h0[c * N * N + j * N + i] = [v[0], v[1], m[0], m[1]];
            } }
        }
        let t = |f: Fmt| g.tex_mips(N as u32, N as u32, f);
        Ok(OceanSim { sea, h0: g.q.buffer_with(&h0), work: g.q.buffer(N * N * 4 * 8), disp: (0..3).map(|_| t(fmt::RGBA32F)).collect(), slope: (0..3).map(|_| t(fmt::RGBA16F)).collect(), mom: (0..3).map(|_| t(fmt::RGBA16F)).collect(), foam: (0..2).map(|_| [t(fmt::R16F), t(fmt::R16F)]).collect(), cur: 0, last: f32::NAN })
    }
    pub fn foam(&self, c: usize) -> Tex { self.foam[c][self.cur].clone() }
    fn step(&mut self, g: &Gfx, t: f32, dt: f32) -> Result<()> {
        let lib = g.lib(&["ocean"], &[])?;
        let p = |n: &str| gpu().compute_pipeline(&lib, n, &[]);
        let (sp, ff, mp) = (p("ocean_spectrum")?, p("ocean_fft")?, p("ocean_maps")?);
        let next = 1 - self.cur;
        for c in 0..3 {
            let s = &self.sea;
            let u = [[s.patches[0], s.patches[1], s.patches[2], t], [s.chop, s.depth, c as f32, dt], [s.foam, if c == 0 { 1.6 } else { 1.1 }, if c == 0 { 0.28 } else { 0.9 }, 0.0]];
            let n = N;
            let mut cmd = g.q.cmd("ocean");
            cmd.compute("spectrum", |e| { e.pipeline(&sp); e.buf(0, &self.h0); e.buf(1, &self.work); e.data(2, &u); e.dispatch(n, n) });
            for d in 0..2u32 { cmd.compute("fft", |e| { e.pipeline(&ff); e.buf(0, &self.work); e.data(1, &[d]); e.dispatch(n, 4) }) }
            let fc = c.min(1);
            cmd.compute("maps", |e| { e.pipeline(&mp); e.buf(0, &self.work); e.tex(0, &self.disp[c]); e.tex(1, &self.slope[c]); e.tex(2, &self.mom[c]); e.tex(3, &self.foam[fc][self.cur]); e.tex(4, &self.foam[fc][next]); e.data(1, &u); e.dispatch(n, n) });
            for t in [&self.disp[c], &self.slope[c], &self.mom[c]] { cmd.mipmaps(t) }
            if c < 2 { cmd.mipmaps(&self.foam[fc][next]) }
            cmd.commit().wait()?;
        }
        self.cur = next;
        Ok(())
    }
    /// Bring the simulation to time t (foam history is replayed when needed).
    pub fn advance(&mut self, g: &Gfx, t: f32) -> Result<()> {
        if self.last == t { return Ok(()) }
        let dt = t - self.last;
        if !(0.0..=0.2).contains(&dt) {
            let n = 24;
            for i in 0..n { self.step(g, t - 0.25 * (n - i) as f32, 0.25)? }
        }
        self.step(g, t, if (0.0..=0.2).contains(&dt) { dt } else { 0.25 })?;
        self.last = t;
        Ok(())
    }
}
fn ln_gamma(x: f32) -> f32 {
    // Lanczos
    let g = [676.5203681218851f64, -1259.1392167224028, 771.32342877765313, -176.61502916214059, 12.507343278686905, -0.13857109526572012, 9.9843695780195716e-6, 1.5056327351493116e-7];
    let x = x as f64 - 1.0;
    let mut a = 0.99999999999980993f64;
    let t = x + 7.5;
    for (i, c) in g.iter().enumerate() { a += c / (x + i as f64 + 1.0) }
    (0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()) as f32
}
