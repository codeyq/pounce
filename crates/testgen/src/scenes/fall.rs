use super::*;

/// Waterfall in a mossy gorge, long-exposure water.
pub struct Fall { seed: u32 }
impl Fall { pub fn new(seed: u32) -> Fall { Fall { seed } } }
impl Scene for Fall {
    fn shaders(&self) -> &'static [&'static str] { &["sdf", "s_fall"] }
    fn frame(&mut self, g: &Gfx, t: f32, _o: &RenderOpts) -> Result<Frame> {
        let mut p = vec![[0f32; 4]; 4];
        p.push(tw("fall", [t + 4.0, 1.0, 0.72, 1.1]));
        p.push(tw("key", [-0.50, 0.80, 0.32, 2.2]));
        p.push(tw("pool", [0.010, 0.042, 0.038, 0.22]));
        Ok(Frame { params: p, tex: vec![g.noise2()?, g.noise3()?], buf: vec![] })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.3);
        let pos = [0.20 - 0.45 * k, 1.05 + 0.10 * k, 8.1 - 0.55 * k];
        Pose::look(pos, [-0.05, 2.05, 0.0], 28.0).dof(5.6, 7.4 - 0.5 * k).gimbal(t * 0.6, self.seed)
    }
}
