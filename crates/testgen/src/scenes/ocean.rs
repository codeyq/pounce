use super::*;
use crate::atmos::*;
use crate::ocean::*;
use pn_gpu::*;

/// Open ocean at golden hour, camera a couple of metres above the swell.
pub struct OceanScene { seed: u32, sim: Option<OceanSim>, sky: Option<SkyTables>, dome: Option<Tex>, atm: Atmos }
impl OceanScene {
    pub fn new(seed: u32) -> OceanScene {
        let atm = Atmos { sun: dir_deg(-8.0, 3.4), mie: 0.9, haze: 0.006, haze_h: 0.30, g: 0.78, alt_km: 0.004, ground: 0.06, ..Default::default() };
        OceanScene { seed, sim: None, sky: None, dome: None, atm }
    }
}
impl Scene for OceanScene {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "ocean", "s_ocean"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        self.sim = Some(OceanSim::new(g, Sea { wind: 10.5, fetch: 110e3, dir_deg: 200.0, swell: 1.3, swell_len: 120.0, swell_dir_deg: 172.0, chop: 1.30, foam: 0.62, ..Default::default() }, self.seed)?);
        self.sky = Some(SkyTables::new(g));
        self.dome = Some(g.tex_mips(1024, 256, fmt::RGBA16F));
        Ok(())
    }
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame> {
        let sim = self.sim.as_mut().context("not prepared")?;
        sim.advance(g, t + 20.0)?;
        let sky = { let s = self.sky.as_mut().unwrap(); s.update(g, &self.atm)?; s.clone() };
        let mut p = self.atm.params().to_vec();
        p.push(tw("cloud", [1.35, 2.0, -1.0, 30.0]));
        p.push(tw("wind", [3.0 + t * 0.006, 0.0, 1.0 + t * 0.010, 0.8]));
        p.push(tw("cirrus", [0.60, 5.0, 4.0, 0.80]));
        p.push(tw("cell", [2.6, 1.0, 110.0, 0.40]));
        p.push(tw("sea", [480.0, 61.0, 7.7, 3.2]));
        p.push(tw("water", [0.008, 0.034, 0.042, 0.9]));
        p.push(tw("misc", [0.0016, 1.0, 0.016, t]));
        let dome = self.dome.clone().unwrap();
        let lib = g.lib(&["atmos", "clouds"], &[])?;
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        g.run(&lib, "cloud_dome", dome.width(), dome.height(), |e| { e.tex(0, &dome); e.tex(1, &sky.trans); e.tex(2, &sky.multi); e.tex(3, &sky.view); e.tex(4, &n2); e.tex(5, &n3); e.data(0, &p) })?;
        g.mipmap(&dome)?;
        let mut tex = vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2, dome];
        tex.extend(sim.disp.iter().cloned());
        tex.extend(sim.slope.iter().cloned());
        tex.extend(sim.mom.iter().cloned());
        tex.extend([sim.foam(0), sim.foam(1), n3]);
        tex.push(sky_view(g, &sky, &|t| self.pose(t, o.dur), t, o, &p, 3, 10)?);
        Ok(Frame { params: p, tex, buf: vec![] })
    }
    fn pose(&self, t: f32, _dur: f32) -> Pose {
        // boat: heave with the swell, slow roll, drifting forward
        let heave = (t * 0.72).sin() * 0.22 + (t * 1.13 + 1.0).sin() * 0.08;
        let pos = [0.0 + t * 0.15, 2.5 + heave, t * 0.8];
        Pose::look(pos, add(pos, dir_deg(-2.5, -1.4)), 56.0).dof(5.6, 45.0).rotate(wobble(t * 0.25, self.seed) * 0.5, (t * 0.72 + 0.6).sin() * 0.35, (t * 0.55).sin() * 0.8).handheld(t, 0.10, 0.0, self.seed)
    }
}
