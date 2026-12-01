use super::*;
use crate::atmos::*;
use crate::terrain::*;

pub struct Night { seed: u32, mode: u32, terr: Option<Terrain>, sky: Option<SkyTables>, moon: V3, prop: V3, eye: V3 }
const TENT: [f32; 2] = [-3.4, 15.0];
impl Night {
    pub fn new(seed: u32, mode: u32) -> Night { Night { seed, mode, terr: None, sky: None, moon: if mode == 0 { dir_deg(205.0, 24.0) } else { dir_deg(150.0, 30.0) }, prop: [0.0; 3], eye: [0.0; 3] } }
}
impl Scene for Night {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "terrain", "landscape", "night", "s_night"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        let h = super::alpine::valley(self.seed);
        let h = detail(g, &h, &Detail { n: 4096, wavelength: 420.0, amp: 170.0, slope: 1.0, branch: 1.6, rough: 16.0, min_h: 12.0, seed: self.seed })?;
        let t = Terrain::new(g, &h)?;
        t.update_shadow(g, self.moon)?;
        let z0 = if self.mode == 0 { -3300.0 } else { -2500.0 };
        let shore = |z: f32, dir: f32| { let mut x = 0.0f32; while h.at(x, z) < 0.8 && x.abs() < 2500.0 { x += dir } x };
        if self.mode == 0 {
            // stand on the bank to the right of the lake (image right is -x)
            let x = shore(z0, -1.0) - 9.0;
            self.eye = [x, h.at(x, z0).max(0.6) + 1.6, z0];
            self.prop = [x + TENT[0], h.at(x + TENT[0], z0 + TENT[1]), z0 + TENT[1]];
        } else {
            let x = shore(z0, -1.0);
            self.eye = [x + 45.0, 1.9, z0];
            let zc = z0 + 95.0;
            let xc = shore(zc, -1.0) - 4.0;
            self.prop = [xc, h.at(xc, zc) - 0.1, zc];
        }
        self.terr = Some(t);
        self.sky = Some(SkyTables::new(g));
        Ok(())
    }
    fn frame(&mut self, g: &Gfx, t: f32, _o: &RenderOpts) -> Result<Frame> {
        let terr = self.terr.as_ref().context("not prepared")?;
        let sky = self.sky.as_ref().unwrap();
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        let mut p = vec![[0f32; 4]; 8];
        p.push(terr.param());
        p.push(if self.mode == 0 { tw("land", [640.0, 1300.0, 520.0, 1.0]) } else { tw("land", [420.0, -300.0, 420.0, 0.9]) });
        p.push(tw("rock", [0.115, 0.113, 0.112, 0.14]));
        p.push(tw("trees", [22.0, 1.5, 0.6, 0.5]));
        p.push(tw("misc", [if self.mode == 0 { 0.006 } else { 0.014 }, self.mode as f32, t, if self.mode == 0 { 1.0 } else { 0.5 }]));
        let pole = norm([0.62, 0.50, -0.60]);
        let ctr = norm(sub([-0.25, 0.10, 0.95], mul(pole, dot([-0.25, 0.10, 0.95], pole))));
        p.push(tw("pole", [pole[0], pole[1], pole[2], if self.mode == 0 { 0.30 } else { 0.05 }]));
        p.push([ctr[0], ctr[1], ctr[2], t * if self.mode == 0 { 0.0035 } else { 0.0008 }]);
        p.push(tw("aurora", [1.0, 0.0, 0.8, 0.35]));
        p.push([self.moon[0], self.moon[1], self.moon[2], if self.mode == 0 { 0.17 } else { 0.10 }]);
        p.push(tw("prop", [self.prop[0], self.prop[1], self.prop[2], if self.mode == 0 { 0.5 } else { -0.5 }]));
        p.push(if self.mode == 0 { tw("amb", [0.022, 0.029, 0.040, 1.0]) } else { tw("amb", [0.018, 0.026, 0.036, 1.0]) });
        let cp = norm([0.15, 0.62, 0.77]);
        p.push([cp[0], cp[1], cp[2], 0.0]);
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2, terr.height.clone(), terr.aux.clone(), terr.shadow.clone(), n3], buf: vec![terr.pyramid.clone()] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.15);
        if self.mode == 0 {
            let pos = add(self.eye, [0.5 - 1.1 * k, 0.1 + 0.15 * k, 0.0]);
            Pose::look(pos, add(pos, dir_deg(8.0, 15.0)), 17.0)
        } else {
            let pos = add(self.eye, [0.0, 0.1, 3.0 * k]);
            Pose::look(pos, add(pos, dir_deg(-12.0, 13.5)), 20.0).gimbal(t, self.seed)
        }
    }
}
