use super::*;
use crate::atmos::*;
use crate::terrain::*;
use pn_gpu::*;

/// Glacial valley with a long lake; the headwall stands at the far end (+z).
pub fn valley(seed: u32) -> Height {
    let s = seed;
    let lake = move |x: f32, z: f32| -> f32 {
        // signed distance-like value, negative inside the lake
        let cx = 260.0 * (z * 0.00085 + 0.6).sin() + 140.0 * noise2(z * 0.0011, 3.7, s);
        let hw = 620.0 * smoothstep(3300.0, 1200.0, z) * smoothstep(-6200.0, -5000.0, z) + 260.0 * noise2(z * 0.0016, 9.1, s ^ 5) + 90.0 * noise2(z * 0.006, 2.2, s ^ 9);
        (x - cx).abs() - hw.max(-200.0)
    };
    cached(&format!("alpine|{seed}|v6"), || {
        let up = move |x: f32, z: f32| {
            let d = lake(x, z);
            let head = smoothstep(2200.0, 4600.0, z);
            let side = smoothstep(80.0, 2300.0, d);
            let n = 0.75 + 0.55 * fbm2(x * 0.00042, z * 0.00042, 4, s ^ 17) + 0.5 * ridged2(x * 0.00028 + 3.0, z * 0.00028, 3, s ^ 23);
            let peak = (-((x - 350.0) / 1500.0).powi(2) - ((z - 5200.0) / 1700.0).powi(2)).exp() * 0.9;
            ((side * 0.72 + head * 0.45 + peak) * n).max(0.0) * 9.0 + 0.02
        };
        let mut h = erode(&Erode { n: 2048, size: 16000.0, uk: 21.0, iters: 150, talus: 1.25, diffuse: 0.012, ..Default::default() }, up, move |x, z| (lake(x, z) < 0.0).then_some(0.0), move |x, z| 5.0 + 0.02 * lake(x, z).max(0.0) + 20.0 * fbm2(x * 0.001, z * 0.001, 4, s));
        // lake bed
        h.map(|x, z, v| { let d = lake(x, z); if d < 0.0 { (d * 0.16).max(-45.0) } else { v.max(0.02 * d.min(40.0)) } });
        h
    })
}
pub struct Alpine { seed: u32, terr: Option<Terrain>, sky: Option<SkyTables>, dome: Option<Tex>, atm: Atmos, h: Option<Height> }
impl Alpine {
    pub fn new(seed: u32) -> Alpine {
        let atm = Atmos { sun: dir_deg(108.0, 7.6), mie: 0.8, haze: 0.030, haze_h: 0.22, haze_base: 1.6, g: 0.76, alt_km: 1.6, ground: 0.15, ..Default::default() };
        Alpine { seed, terr: None, sky: None, dome: None, atm, h: None }
    }
}
impl Scene for Alpine {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "terrain", "landscape", "s_alpine"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        let h = valley(self.seed);
        logi!("testgen", "valley range {:?}", h.range());
        let h = detail(g, &h, &Detail { n: 4096, wavelength: 420.0, amp: 170.0, slope: 1.0, branch: 1.6, rough: 16.0, min_h: 12.0, seed: self.seed })?;
        let t = Terrain::new(g, &h)?;
        t.update_shadow(g, self.atm.sun)?;
        self.terr = Some(t);
        self.h = Some(h);
        self.sky = Some(SkyTables::new(g));
        self.dome = Some(g.tex_mips(1024, 256, fmt::RGBA16F));
        Ok(())
    }
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame> {
        let sky = { let s = self.sky.as_mut().unwrap(); s.update(g, &self.atm)?; s.clone() };
        let terr = self.terr.as_ref().context("not prepared")?;
        let mut p = self.atm.params().to_vec();
        p.push(tw("cloud", [3.6, 4.4, -1.0, 14.0]));
        p.push(tw("wind", [1.0 + t * 0.004, 0.0, 0.5, 0.5]));
        p.push(tw("cirrus", [0.55, 5.0, 4.0, 0.7]));
        p.push(tw("cell", [2.6, 1.0, 90.0, 0.13]));
        p.push(terr.param());
        p.push(tw("land", [640.0, 1050.0, 520.0, 1.0]));
        p.push(tw("rock", [0.115, 0.113, 0.112, 0.14]));
        p.push(tw("trees", [24.0, 1.5, 0.6, 0.5]));
        p.push(tw("mist", [0.0060, 70.0, 0.018, t]));
        p.push(tw("lake", [0.010, 0.045, 0.050, 0.0]));
        let dome = self.dome.clone().unwrap();
        let lib = g.lib(&["atmos", "clouds"], &[])?;
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        g.run(&lib, "cloud_dome", dome.width(), dome.height(), |e| { e.tex(0, &dome); e.tex(1, &sky.trans); e.tex(2, &sky.multi); e.tex(3, &sky.view); e.tex(4, &n2); e.tex(5, &n3); e.data(0, &p) })?;
        g.mipmap(&dome)?;
        let vs = sky_view(g, &sky, &|t| self.pose(t, o.dur), t, o, &p, 3, 10)?;
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2, dome, terr.height.clone(), terr.aux.clone(), terr.shadow.clone(), n3, vs], buf: vec![terr.pyramid.clone()] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.25);
        let z = -3600.0 + 95.0 * k;
        let pos = [60.0 + 12.0 * k, 11.0 + 7.0 * k, z];
        Pose::look(pos, add(pos, dir_deg(2.0 - 1.0 * k, 4.2)), 30.0).drone(t, self.seed)
    }
}
