use super::*;
use crate::atmos::*;
use crate::terrain::*;

fn heights(seed: u32) -> Height {
    cached(&format!("desert|{seed}|v4"), || {
        let s = seed ^ 0x77;
        let roll = |z: f32| 5.5 * (z / 520.0 + 0.4).sin() + 3.2 * (z / 233.0 + 1.0).sin();
        let mut h = build(4096, 16000.0, move |x, z| {
            let plain = roll(z) + smoothstep(30.0, 900.0, x.abs()) * (10.0 * fbm2(x / 700.0, z / 700.0, 4, s) + 22.0 * fbm2(x / 2600.0, z / 2600.0, 3, s ^ 3)) + smoothstep(6.0, 40.0, x.abs()) * 0.35 * fbm2(x / 23.0, z / 23.0, 3, s ^ 8) - 0.10 * smoothstep(3.6, 6.5, x.abs());
            // buttes: warped cellular plateaus away from the road
            let d = x.abs();
            let wx = x + 160.0 * fbm2(x / 420.0, z / 420.0, 4, s ^ 11);
            let wz = z + 160.0 * fbm2(x / 420.0 + 7.0, z / 420.0, 4, s ^ 12);
            let m = 0.55 + 0.75 * fbm2(wx / 1500.0 + 2.3, wz / 1500.0 + 0.7, 3, s ^ 21) + 0.05 * ridged2(x / 60.0, z / 60.0, 3, s ^ 31) - 0.25 * smoothstep(900.0, 250.0, d) - 0.35 * smoothstep(1500.0, -500.0, z);
            let talus = smoothstep(0.42, 0.66, m) * 95.0;
            let cliff = smoothstep(0.640, 0.675, m) * 150.0 + smoothstep(0.70, 0.715, m) * 55.0;
            let range = smoothstep(4500.0, 7600.0, z) * (260.0 + 620.0 * ridged2(x / 2400.0 + 1.0, z / 2400.0, 5, s ^ 41));
            plain + talus + cliff + range
        });
        avalanche(&mut h, 3.2, 4);
        h
    })
}
pub struct Desert { seed: u32, terr: Option<Terrain>, h: Option<Height>, sky: Option<SkyTables>, atm: Atmos }
impl Desert { pub fn new(seed: u32) -> Desert { Desert { seed, terr: None, h: None, sky: None, atm: Atmos { sun: dir_deg(-118.0, 19.0), mie: 0.8, haze: 0.012, haze_h: 1.0, g: 0.74, alt_km: 1.5, ground: 0.3, ..Default::default() } } } }
impl Scene for Desert {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "terrain", "landscape", "foliage", "s_desert"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        let h = heights(self.seed);
        let t = Terrain::new(g, &h)?;
        t.update_shadow(g, self.atm.sun)?;
        self.terr = Some(t);
        self.h = Some(h);
        self.sky = Some(SkyTables::new(g));
        Ok(())
    }
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame> {
        let sky = { let s = self.sky.as_mut().unwrap(); s.update(g, &self.atm)?; s.clone() };
        let terr = self.terr.as_ref().context("not prepared")?;
        let mut p = self.atm.params().to_vec();
        p.push(tw("cloud", [3.0, 4.0, 0.28, 40.0]));
        p.push(tw("wind", [1.0 + t * 0.01, 0.0, 0.5, 0.9]));
        p.push(tw("cirrus", [0.30, 7.0, 4.2, 0.7]));
        p.push(tw("cell", [2.4, 1.0, 90.0, 0.21]));
        p.push(terr.param());
        p.push(tw("sand", [0.36, 0.235, 0.150, 0.55]));
        p.push(tw("rock", [0.30, 0.160, 0.098, 0.060]));
        p.push(tw("car", [330.0 - 24.0 * t, 1.85, 1.0, t]));
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        let vs = sky_view(g, &sky, &|t| self.pose(t, o.dur), t, o, &p, 3, 10)?;
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2.clone(), n2, terr.height.clone(), terr.aux.clone(), terr.shadow.clone(), n3, vs], buf: vec![terr.pyramid.clone()] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = t / dur.max(0.1);
        let z = -1450.0 + 9.0 * t;
        let g = self.h.as_ref().map(|h| h.at(0.0, z)).unwrap_or(0.0);
        let pos = [0.35, g + 2.4 + 2.2 * ease(k), z];
        Pose::look(pos, add(pos, dir_deg(0.0, -0.6)), 55.0).dof(8.0, 60.0).drone(t, self.seed)
    }
}
