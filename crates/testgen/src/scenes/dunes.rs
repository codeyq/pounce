use super::*;
use crate::atmos::*;
use crate::terrain::*;

/// Crest line of the hero dune: x position and height at z.
fn crest(z: f32) -> (f32, f32) {
    let x = 46.0 * ((z + 40.0) / 150.0).sin() + 16.0 * (z / 67.0 + 1.3).sin() + 0.06 * z;
    let h = 58.0 * smoothstep(-620.0, -180.0, z) * smoothstep(760.0, 120.0, z) * (1.0 + 0.16 * (z / 118.0 + 2.0).sin()) + 6.0 * smoothstep(-620.0, -500.0, z);
    (x, h)
}
fn dune_field(seed: u32) -> Height {
    cached(&format!("dunes|{seed}|v3"), || {
        let s = seed;
        // asymmetric ridge profile: long windward ramp, crest, slip face
        let prof = |f: f32| { let f = f.rem_euclid(1.0); let c = 0.70; if f < c { let u = f / c; (u * std::f32::consts::FRAC_PI_2).sin().powf(1.25) } else { let u = (f - c) / (1.0 - c); (1.0 - u).powf(1.15) } };
        let set = move |x: f32, z: f32, ang: f32, wl: f32, warp: f32, amp: f32, k: u32| {
            let (sn, cs) = ang.to_radians().sin_cos();
            let (u, v) = (x * cs + z * sn, -x * sn + z * cs);
            let w = fbm2(u / (wl * 3.2) + 3.1 * k as f32, v / (wl * 2.1), 3, s ^ (k * 77)) * warp;
            let a = (0.62 + 0.75 * fbm2(u / (wl * 3.5) + 9.0, v / (wl * 3.0), 3, s ^ (k * 131 + 5))).clamp(0.0, 1.25);
            prof(u / wl + w + 0.12 * (v / (wl * 0.9)).sin()) * amp * a
        };
        let f = move |x: f32, z: f32| {
            let a = set(x, z, 62.0, 620.0, 1.35, 92.0, 1);
            let b = set(x, z, 8.0, 430.0, 1.1, 46.0, 2);
            let c = set(x, z, 95.0, 190.0, 0.8, 13.0, 3);
            let big = 26.0 * fbm2(x / 1900.0, z / 1900.0, 3, s ^ 99);
            // soft maximum keeps crests of both families
            let k = 18.0;
            let m = a.max(b) + k * 0.25 * (1.0 - ((a - b).abs() / k).min(1.0)).powi(2);
            let field = m + c * (1.0 - smoothstep(20.0, 80.0, m)) + big;
            // hero dune: an S-shaped crest running away from the camera, slip face on +x
            let (cx, hc) = crest(z);
            let u = x - cx;
            let hero = if u < 0.0 { let w = 4.4 * hc.max(1.0); let q = (1.0 + u / w).max(0.0); hc * q * q * (1.6 - 0.6 * q) } else { hc - 0.66 * u } - 6.0;
            let near = smoothstep(900.0, 250.0, (x - cx).abs()) * smoothstep(1500.0, 700.0, z) * smoothstep(-1200.0, -500.0, z);
            let field = lerp(field, field * 0.42, near);
            let k = 9.0;
            hero.max(field) + k * 0.25 * (1.0 - ((hero - field).abs() / k).min(1.0)).powi(2)
        };
        let mut h = build(2048, 6000.0, f);
        avalanche(&mut h, 0.63, 420);
        h.blur(1, 1);
        let mut h = double(&h);
        avalanche(&mut h, 0.64, 40);
        h
    })
}
pub struct Dunes { seed: u32, terr: Option<Terrain>, h: Option<Height>, sky: Option<SkyTables>, atm: Atmos, crest: Vec<[f32; 2]>, eye: V3 }
impl Dunes { pub fn new(seed: u32) -> Dunes { Dunes { seed, terr: None, h: None, sky: None, atm: Atmos { sun: dir_deg(-74.0, 10.5), mie: 1.3, haze: 0.09, haze_h: 1.0, g: 0.74, alt_km: 0.5, ground: 0.35, ..Default::default() }, crest: vec![], eye: [0.0; 3] } } }
impl Scene for Dunes {
    fn shaders(&self) -> &'static [&'static str] { &["atmos", "clouds", "terrain", "s_dunes"] }
    fn prepare(&mut self, g: &Gfx) -> Result<()> {
        let h = dune_field(self.seed);
        logi!("testgen", "dunes {:?}", h.range());
        let t = Terrain::new(g, &h)?;
        t.update_shadow(g, self.atm.sun)?;
        self.terr = Some(t);
        self.sky = Some(SkyTables::new(g));
        // the walker follows the crest (highest point across the ridge near the design line)
        for k in 0..300 {
            let z = -210.0 + k as f32 * 1.5;
            let (cx, _) = crest(z);
            let b = (-16..=16).map(|i| cx + i as f32 * 0.75).max_by(|a, b| h.at(*a, z).total_cmp(&h.at(*b, z))).unwrap();
            let x = match self.crest.last() { Some(l) => lerp(l[0], b, 0.35), None => b };
            self.crest.push([x, z]);
        }
        self.eye = [-84.0, 82.0, -405.0];
        logi!("testgen", "dune eye {:?}", self.eye);
        self.h = Some(h);
        Ok(())
    }
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame> {
        let sky = { let s = self.sky.as_mut().unwrap(); s.update(g, &self.atm)?; s.clone() };
        let terr = self.terr.as_ref().context("not prepared")?;
        let h = self.h.as_ref().unwrap();
        let mut p = self.atm.params().to_vec();
        p.push(tw("cloud", [3.6, 4.4, -1.0, 14.0]));
        p.push(tw("wind", [1.0, 0.0, 0.5 + t * 0.006, 0.5]));
        p.push(tw("cirrus", [0.34, 7.0, 4.0, 0.7]));
        p.push(tw("cell", [2.6, 1.0, 90.0, 0.63]));
        p.push(terr.param());
        p.push(tw("sand", [0.46, 0.285, 0.155, 1.0]));
        let s = (1.2 * t) / 1.5 + 40.0;
        let i = (s as usize).min(self.crest.len() - 4);
        let f = s - i as f32;
        let (a, b, c) = (self.crest[i], self.crest[i + 1], self.crest[i + 3]);
        let (x, z) = (lerp(a[0], b[0], f), lerp(a[1], b[1], f));
        let d = norm([c[0] - a[0], 0.0, c[1] - a[1]]);
        p.push([x, h.at(x, z) - 0.03, z, t * 5.4]);
        p.push([d[0], d[2], 1.0, 0.0]);
        let (n2, n3) = (g.noise2()?, g.noise3()?);
        let vs = sky_view(g, &sky, &|t| self.pose(t, o.dur), t, o, &p, 3, 10)?;
        Ok(Frame { params: p, tex: vec![sky.trans.clone(), sky.multi.clone(), sky.view.clone(), n2.clone(), n2, terr.height.clone(), terr.aux.clone(), terr.shadow.clone(), n3, vs], buf: vec![terr.pyramid.clone()] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.2);
        let pos = add(self.eye, [3.0 * k, 5.0 * k, 24.0 * k]);
        Pose::look(pos, add(pos, dir_deg(11.5 - 1.5 * k, -9.5)), 33.0).drone(t, self.seed)
    }
}
