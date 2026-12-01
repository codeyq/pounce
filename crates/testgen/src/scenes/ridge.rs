use super::*;
use crate::atmos::*;
use crate::terrain::*;

/// High massif without lakes: ridges radiating from a few summits.
pub fn massif(seed: u32) -> Height {
    cached(&format!("massif|{seed}|v3"), || {
        let s = seed ^ 0x51;
        let up = move |x: f32, z: f32| {
            let r = x.hypot(z);
            let n = 0.55 + 0.6 * fbm2(x * 0.00022, z * 0.00022, 4, s) + 0.7 * ridged2(x * 0.00020 + 1.7, z * 0.00020, 3, s ^ 23);
            (smoothstep(11500.0, 2500.0, r) * n + 0.75 * (-((x - 600.0) / 1500.0).powi(2) - ((z - 900.0) / 1500.0).powi(2)).exp() + 0.5 * (-((x + 3800.0) / 1300.0).powi(2) - ((z + 900.0) / 1300.0).powi(2)).exp()).max(0.0) * 9.0 + 0.02
        };
        erode(&Erode { n: 2048, size: 24000.0, uk: 27.0, iters: 150, talus: 1.25, diffuse: 0.012, ..Default::default() }, up, |_, _| None, move |x, z| 5.0 + 20.0 * fbm2(x * 0.001, z * 0.001, 4, s))
    })
}
pub struct Ridge { seed: u32, terr: Option<Terrain>, sky: Option<SkyTables>, eye: V3, look: V3, peak: f32 }
impl Ridge { pub fn new(seed: u32) -> Ridge { Ridge { seed, terr: None, sky: None, eye: [0.0; 3], look: [0.0, 0.0, 1.0], peak: 3000.0 } } }
const SPEED: f32 = 40.0;
impl Ridge {
    fn atm(&self, t: f32) -> Atmos { Atmos { sun: dir_deg(58.0 + t * 0.10, 3.4 + t * 0.30), mie: 0.7, haze: 0.0, g: 0.78, alt_km: 1.2, ground: 0.5, ..Default::default() } }
}
impl Scene for Ridge {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "terrain", "landscape", "s_ridge"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        let h = massif(self.seed);
        let h = detail(g, &h, &Detail { n: 4096, wavelength: 520.0, amp: 210.0, slope: 1.0, branch: 1.6, rough: 20.0, min_h: 12.0, seed: self.seed + 3 })?;
        let (_, hi) = h.range();
        self.peak = hi;
        // summit and a vantage point: a shoulder 6-8 km away with a free line of sight, sun off to the left front
        let k = h.h.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|v| v.0).unwrap_or(0);
        let (px, pz) = h.pos(k % h.n, k / h.n);
        let mut best = (f32::MIN, [0.0; 3]);
        for a in 0..72 { for r in 0..6 {
            let an = (a as f32 * 5.0).to_radians();
            let rr = 7000.0 + r as f32 * 500.0;
            let (x, z) = (px - rr * an.sin(), pz - rr * an.cos());
            if x.abs() > 10500.0 || z.abs() > 10500.0 { continue }
            let y = h.at(x, z);
            // prefer high ground and a view direction near azimuth 0 (sun stays 58 deg to the side)
            let mut s = y / hi - 0.5 * (1.0 - an.cos());
            let eye = [x, y + 45.0, z];
            for q in 1..30 { let f = q as f32 / 30.0; let l = mix3(eye, [px, hi * 0.80, pz], f); if h.at(l[0], l[2]) > l[1] { s -= 0.06 } }
            if s > best.0 { best = (s, eye) }
        } }
        self.eye = [best.1[0], best.1[1].max(hi * 0.64), best.1[2]];
        self.look = [px, hi * 0.62, pz];
        logi!("testgen", "ridge eye {:?} look {:?} peak {hi}", self.eye, self.look);
        self.terr = Some(Terrain::new(g, &h)?);
        self.sky = Some(SkyTables::new(g));
        Ok(())
    }
    fn frame(&mut self, g: &Gfx, t: f32, _o: &RenderOpts) -> Result<Frame> {
        let atm = self.atm(t);
        let terr = self.terr.as_ref().context("not prepared")?;
        terr.update_shadow(g, atm.sun)?;
        let sky = self.sky.as_mut().unwrap();
        sky.update(g, &atm)?;
        let w = t * SPEED * 0.008; // km of wind travel
        let mut p = atm.params().to_vec();
        let top = atm.alt_km + self.peak * 0.50e-3;
        p.push(tw("cloud", [top - 0.55, top, 0.5, 34.0]));
        p.push(tw("wind", [w, -t * SPEED * 0.0006, w * 0.45, 0.5]));
        p.push(tw("cirrus", [0.52, 7.0, 4.6, 1.0]));
        p.push(tw("cell", [2.6, 1.0, 120.0, 0.37]));
        p.push(terr.param());
        p.push(tw("land", [500.0, 900.0, 520.0, 0.0]));
        p.push(tw("rock", [0.115, 0.113, 0.112, 0.14]));
        p.push(tw("trees", [20.0, 1.5, 0.6, 0.8]));
        p.push([0.0; 4]);
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2.clone(), n2, terr.height.clone(), terr.aux.clone(), terr.shadow.clone(), n3], buf: vec![terr.pyramid.clone()] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = t / dur.max(0.1);
        let pos = add(self.eye, [0.0, 0.0, 0.0]);
        let mut p = Pose::look(pos, self.look, 32.0).rotate(3.5 * (k - 0.5), 0.6, 0.0);
        p.up = [0., 1., 0.];
        p
    }
}
