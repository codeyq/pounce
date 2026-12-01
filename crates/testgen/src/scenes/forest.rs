use super::*;

/// Beech forest in morning mist; a walker ahead on the path.
pub struct Forest { seed: u32 }
impl Forest { pub fn new(seed: u32) -> Forest { Forest { seed } } }
fn path_x(z: f32) -> f32 { 1.5 * (z * 0.11 + 0.4).sin() + 0.55 * (z * 0.27 + 1.0).sin() }
impl Scene for Forest {
    fn shaders(&self) -> &'static [&'static str] { &["sdf", "foliage", "s_forest"] }
    fn frame(&mut self, g: &Gfx, t: f32, _o: &RenderOpts) -> Result<Frame> {
        let s = dir_deg(9.0, 27.0);
        let mut p = vec![[0f32; 4]; 4];
        p.push(tw("sun", [s[0], s[1], s[2], 5.5]));
        p.push(tw("fog", [0.030, 0.085, 0.9, t]));
        let z = 12.5 + 1.15 * t;
        p.push([path_x(z) - 0.1, z, t * 5.6, 1.0]);
        p.push(tw("tint", [0.36, 0.34, 0.27, 0.02]));
        Ok(Frame { params: p, tex: vec![g.noise2()?, g.noise3()?], buf: vec![] })
    }
    fn pose(&self, t: f32, _dur: f32) -> Pose {
        let z = 0.95 * t;
        let pos = [path_x(z) * 0.85 + 0.25, 1.62 + 0.018 * (t * 10.4).sin(), z];
        Pose::look(pos, [path_x(z + 11.0) * 0.9, 1.95, z + 11.0], 32.0).dof(4.0, 9.0).handheld(t * 1.3, 0.35, 0.010, self.seed)
    }
}
