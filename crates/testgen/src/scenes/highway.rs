use super::*;
use crate::atmos::*;
use pn_gpu::*;

/// Car-mounted shot on a highway in the blue hour.
pub struct Highway { seed: u32, sky: Option<SkyTables>, atm: Atmos }
const V: f32 = 27.0;
fn xc(z: f32) -> f32 { 26.0 * (z / 410.0 + 0.5).sin() + 9.0 * (z / 173.0).sin() }
fn xcd(z: f32) -> f32 { 26.0 / 410.0 * (z / 410.0 + 0.5).cos() + 9.0 / 173.0 * (z / 173.0).cos() }
impl Highway { pub fn new(seed: u32) -> Highway { Highway { seed, sky: None, atm: Atmos { sun: dir_deg(14.0, -3.6), e0: 4.0, mie: 1.4, g: 0.76, alt_km: 0.2, ground: 0.2, gain: 60.0, ..Default::default() } } } }
impl Scene for Highway {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "sdf", "s_highway"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> { self.sky = Some(SkyTables::new(g)); Ok(()) }
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame> {
        let sky = { let s = self.sky.as_mut().unwrap(); s.update(g, &self.atm)?; s.clone() };
        let z = 60.0 + V * t;
        let mut p = self.atm.params().to_vec();
        p.push(tw("cloud", [2.4, 3.2, 0.34, 26.0]));
        p.push(tw("wind", [1.0 + t * 0.004, 0.0, 0.5, 0.5]));
        p.push(tw("cirrus", [0.55, 5.0, 4.0, 0.7]));
        p.push(tw("cell", [3.0, 1.0, 110.0, 0.43]));
        p.push(tw("drive", [z, 10.0, 0.75, t]));
        // traffic: x relative to the road axis, z, -, kind (1 car, 2 car oncoming, 3 lorry)
        let cars: Vec<[f32; 4]> = vec![
            [-4.75, z + 34.0 + 1.6 * t, 0.0, 1.0], [-1.0, z + 72.0 - 1.1 * t, 0.0, 1.0], [-4.75, z + 128.0 - 4.2 * t, 0.0, 3.0],
            [7.0, z + 260.0 - (V + 26.0) * t * 0.98, 0.0, 2.0], [10.8, z + 420.0 - (V + 22.0) * t, 0.0, 2.0], [7.0, z + 520.0 - (V + 28.0) * t, 0.0, 2.0],
        ];
        let gantry = 360.0;
        let mut b: Vec<[f32; 4]> = vec![];
        let mut add_l = |x: f32, y: f32, zz: f32, r: f32, c: [f32; 3]| { b.push([x, y, zz, r]); b.push([c[0], c[1], c[2], 0.0]) };
        for c in &cars {
            if c[3] < 1.5 || c[3] > 2.5 { let w = if c[3] > 2.5 { 0.95 } else { 0.66 }; for s in [-w, w] { add_l(xc(c[1]) + c[0] + s, if c[3] > 2.5 { 0.95 } else { 0.84 }, c[1] - if c[3] > 2.5 { 4.9 } else { 2.3 }, 0.07, [5.0, 0.28, 0.14]) } }
            else if c[1] > z + 4.0 { for s in [-0.66, 0.66] { add_l(xc(c[1]) + c[0] + s, 0.70, c[1] - 2.25, 0.09, [95.0, 92.0, 84.0]) } }
        }
        let k0 = (z / 45.0).floor();
        for i in 0..12 { let zz = (k0 + i as f32) * 45.0; if zz > z + 3.0 { add_l(xc(zz) - 8.4, 9.55, zz, 0.16, [34.0, 17.5, 4.2]) } }
        // distant traffic and the town ahead
        for i in 0..46 { let f = hash_f(i, 1, self.seed); let zz = z + 520.0 + 1500.0 * f; let side = hash_f(i, 2, self.seed) < 0.5; let drift = ((t * if side { -0.06 } else { 0.004 }) + hash_f(i, 5, self.seed)).rem_euclid(1.0); let zz = if side { z + 420.0 + 1400.0 * drift } else { zz }; let c = if side { [60.0, 56.0, 48.0] } else { [4.2, 0.25, 0.12] }; add_l(xc(zz) + if side { 7.0 + 3.7 * hash_f(i, 3, self.seed) } else { -2.8 - 2.0 * hash_f(i, 3, self.seed) }, 0.75, zz, 0.12, c) }
        for i in 0..60 { let a = -0.5 + 1.0 * hash_f(i, 8, self.seed); let d = 2500.0 + 3000.0 * hash_f(i, 9, self.seed); let warm = hash_f(i, 10, self.seed); add_l(xc(z) + a * d, 8.0 + 40.0 * hash_f(i, 11, self.seed).powi(3), z + d, 0.4, if warm < 0.8 { [26.0, 15.0, 5.0] } else { [18.0, 20.0, 22.0] }) }
        let n = (b.len() / 2) as f32;
        p.push(tw("sky", [1.0, 1.0, gantry, n]));
        p.extend(cars);
        let vs = sky_view(g, &sky, &|t| self.pose(t, o.dur), t, o, &p, 3, 10)?;
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), g.noise2()?, vs], buf: vec![g.q.buffer_with(&b)] })
    }
    fn finish(&mut self, g: &Gfx, img: Tex, u: &FrameU, f: &Frame) -> Result<Tex> {
        let out = g.tex(img.width(), img.height(), img.format());
        let lib = g.lib(&["atmos", "clouds", "sdf", "s_highway"], &["integrator"])?;
        let n = (f.buf[0].len() / 32) as u32;
        g.run(&lib, "lights", img.width(), img.height(), |e| { e.tex(0, &img); e.tex(1, &out); e.data(0, &[*u]); e.buf(1, &f.buf[0]); e.data(2, &[[n, 0, 0, 0]]) })?;
        Ok(out)
    }
    fn pose(&self, t: f32, _dur: f32) -> Pose {
        let z = 60.0 + V * t;
        let pos = [xc(z) - 2.75, 1.45, z];
        let za = z + 55.0;
        let at = [xc(za) - 2.6, 1.95, za];
        let mut p = Pose::look(pos, at, 32.0).dof(2.8, 28.0).handheld(t * 2.2, 0.10, 0.006, self.seed);
        p.up = norm([xcd(z) * 0.06, 1.0, 0.0]);
        p
    }
}
