use super::*;
use crate::atmos::*;
use crate::terrain::*;
use pn_gpu::*;

pub struct Terraces { seed: u32, terr: Option<Terrain>, h: Option<Height>, sky: Option<SkyTables>, dome: Option<Tex>, atm: Atmos }
impl Terraces { pub fn new(seed: u32) -> Terraces { Terraces { seed, terr: None, h: None, sky: None, dome: None, atm: Atmos { sun: dir_deg(17.0, 6.2), mie: 1.1, haze: 0.05, haze_h: 0.35, g: 0.76, alt_km: 1.2, ground: 0.15, ..Default::default() } } } }
fn hills(seed: u32) -> Height {
    cached(&format!("terraces|{seed}|v2"), || {
        let s = seed ^ 0x3c;
        // an amphitheatre: slopes fall from both sides into a valley that opens away from the camera
        build(1024, 2400.0, move |x, z| {
            let w = 70.0 * fbm2(x / 420.0, z / 420.0, 3, s);
            let v = (x + w + 40.0 * (z / 260.0).sin()).abs();
            let side = 0.30 * v + 34.0 * smoothstep(60.0, 420.0, v);
            let spur = 46.0 * fbm2(x / 300.0 + 3.0, z / 300.0, 4, s ^ 7);
            let fall = -0.085 * z;
            let far = 150.0 * smoothstep(420.0, 1100.0, z) * (0.6 + 0.7 * fbm2(x / 500.0, z / 500.0, 4, s ^ 9));
            60.0 + side + spur + fall + far + 5.0 * fbm2(x / 70.0, z / 70.0, 3, s ^ 11)
        })
    })
}
impl Scene for Terraces {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "terrain", "landscape", "foliage", "sdf", "s_terrace"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        let mut h = hills(self.seed);
        h.blur(2, 2);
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
        p.push(tw("cloud", [2.2, 3.0, 0.30, 26.0]));
        p.push(tw("wind", [1.0 + t * 0.004, 0.0, 0.5, 0.6]));
        p.push(tw("cirrus", [0.50, 5.0, 3.6, 0.8]));
        p.push(tw("cell", [2.4, 1.0, 90.0, 0.83]));
        p.push(terr.param());
        p.push(tw("ter", [1.7, 0.30, 0.45, t]));
        p.push(tw("mist", [0.0035, 118.0, 0.0, 0.0]));
        p.push(tw("hut0", [-46.0, 60.0, 0.5, 1.0]));
        p.push(tw("hut1", [-58.0, 72.0, 1.1, 0.9]));
        p.push(tw("hut2", [92.0, 150.0, -0.4, 1.0]));
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        let dome = self.dome.clone().unwrap();
        let lib = g.lib(&["atmos", "clouds"], &[])?;
        g.run(&lib, "cloud_dome", dome.width(), dome.height(), |e| { e.tex(0, &dome); e.tex(1, &sky.trans); e.tex(2, &sky.multi); e.tex(3, &sky.view); e.tex(4, &n2); e.tex(5, &n3); e.data(0, &p) })?;
        g.mipmap(&dome)?;
        let vs = sky_view(g, &sky, &|t| self.pose(t, o.dur), t, o, &p, 3, 10)?;
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2, dome, terr.height.clone(), terr.aux.clone(), terr.shadow.clone(), n3, vs], buf: vec![terr.pyramid.clone()] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.2);
        let a = -0.10 + 0.20 * k;
        let z = -190.0 + 30.0 * k;
        let y = self.h.as_ref().map(|h| h.at(20.0, -190.0)).unwrap_or(120.0);
        let pos = [26.0 - 40.0 * a * 4.0, y + 46.0 + 6.0 * k, z];
        Pose::look(pos, [0.0, 92.0, 70.0], 30.0).rotate(0.0, 4.0, 0.0).drone(t, self.seed)
    }
}
