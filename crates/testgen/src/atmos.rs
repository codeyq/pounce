//! Sky tables shared by all outdoor scenes.
use crate::engine::*;
use crate::math::*;
use pn_base::*;
use pn_gpu::*;

#[derive(Copy, Clone, Debug)]
pub struct Atmos { pub sun: V3, pub e0: f32, pub mie: f32, pub haze: f32, pub haze_h: f32, pub haze_base: f32, pub g: f32, pub alt_km: f32, pub ground: f32, pub gain: f32, pub tint: [f32; 3], pub sun_rad: f32 }
impl Default for Atmos { fn default() -> Self { Atmos { sun: dir_deg(0.0, 30.0), e0: 4.0, mie: 1.0, haze: 0.0, haze_h: 0.3, haze_base: 0.0, g: 0.80, alt_km: 0.0, ground: 0.2, gain: 1.0, tint: [1.056, 0.985, 0.925], sun_rad: 0.00467 } } }
impl Atmos {
    pub fn params(&self) -> [[f32; 4]; 4] { [[self.sun[0], self.sun[1], self.sun[2], self.e0], [self.mie, self.haze, self.haze_h, self.g], [self.alt_km, self.ground, self.haze_base, self.gain], [self.tint[0], self.tint[1], self.tint[2], self.sun_rad]] }
}
#[derive(Clone)]
pub struct SkyTables { pub trans: Tex, pub multi: Tex, pub view: Tex, key: Option<[[f32; 4]; 4]> }
impl SkyTables {
    pub fn new(g: &Gfx) -> SkyTables { SkyTables { trans: g.tex(256, 64, fmt::RGBA32F), multi: g.tex(48, 48, fmt::RGBA32F), view: g.tex(768, 512, fmt::RGBA32F), key: None } }
    pub fn update(&mut self, g: &Gfx, a: &Atmos) -> Result<()> {
        let p = a.params();
        if self.key == Some(p) { return Ok(()) }
        let lib = g.lib(&["atmos"], &[])?;
        // transmittance and multiple scattering do not depend on the sun position
        if self.key.is_none_or(|k| k[1] != p[1] || k[2] != p[2]) {
            g.run(&lib, "atmos_trans", 256, 64, |e| { e.tex(0, &self.trans); e.data(0, &p) })?;
            g.run(&lib, "atmos_multi", 48, 48, |e| { e.tex(0, &self.trans); e.tex(1, &self.multi); e.data(0, &p) })?;
        }
        g.run(&lib, "atmos_sky", 768, 512, |e| { e.tex(0, &self.trans); e.tex(1, &self.multi); e.tex(2, &self.view); e.data(0, &p) })?;
        self.key = Some(p);
        Ok(())
    }
}

/// Per-frame low-resolution view of sky and clouds (see `cloud_view`).
pub fn sky_view(g: &Gfx, sky: &SkyTables, pose: &dyn Fn(f32) -> Pose, t: f32, o: &RenderOpts, params: &[[f32; 4]], div: u32, spp: u32) -> Result<Tex> {
    let (w, h) = ((o.w / div).max(64), (o.h / div).max(64));
    let out = g.tex(w, h, fmt::RGBA16F);
    let mut u = uniforms(pose, t, o, params)?;
    u.tile = [0, 0, spp, hash64(&t.to_bits().to_le_bytes(), o.seed as u64) as u32];
    let lib = g.lib(&["atmos", "clouds"], &[])?;
    let (n2, n3) = (g.noise2()?, g.noise3()?);
    g.run(&lib, "cloud_view", w, h, |e| { e.tex(0, &out); e.tex(1, &sky.trans); e.tex(2, &sky.multi); e.tex(3, &sky.view); e.tex(4, &n2); e.tex(5, &n3); e.data(0, &[u]) })?;
    Ok(out)
}
