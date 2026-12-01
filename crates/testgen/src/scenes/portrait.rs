use super::*;
use pn_gpu::*;

/// Head-and-shoulders studio portrait of a sculpted subject with closed eyes, knit hat and turtleneck.
pub struct Portrait { seed: u32 }
impl Portrait { pub fn new(seed: u32) -> Portrait { Portrait { seed } } }
impl Scene for Portrait {
    fn shaders(&self) -> &'static [&'static str] { &["sdf", "s_portrait"] }
    fn frame(&mut self, g: &Gfx, t: f32, o: &RenderOpts) -> Result<Frame> {
        let k = ease(t / o.dur.max(0.1));
        let mut p = vec![[0f32; 4]; 4];
        let yaw = 0.62 - 0.20 * k + 0.02 * wobble(t * 0.5, 3);
        p.push(tw("pose", [yaw, 0.05 + 0.03 * wobble(t * 0.35, 5), (t * 1.5).sin(), t]));
        p.push(tw("key", [-0.85, 0.55, 0.75, 5.2]));
        p.push(tw("rim", [0.75, 0.35, -0.85, 22.0]));
        p.push(tw("fill", [0.16, 0.0, 0.0, 1.0]));
        let mut b: Vec<[f32; 4]> = vec![];
        for i in 0..16 { let h = |k: i32| hash_f(i, k, self.seed); let c = match i % 4 { 0 => [1.0, 0.62, 0.28], 1 => [0.95, 0.80, 0.55], 2 => [0.35, 0.62, 0.95], _ => [1.0, 0.70, 0.40] }; let a = 0.10 + 0.32 * h(4); b.push([-1.5 + 3.0 * h(1), -0.45 + 1.1 * h(2), -2.2 - 2.2 * h(3), 0.0]); b.push([c[0] * a, c[1] * a, c[2] * a, 0.0]) }
        Ok(Frame { params: p, tex: vec![g.noise2()?, g.noise3()?], buf: vec![g.q.buffer_with(&b)] })
    }
    fn finish(&mut self, g: &Gfx, img: Tex, u: &FrameU, f: &Frame) -> Result<Tex> {
        let out = g.tex(img.width(), img.height(), img.format());
        let lib = g.lib(&["sdf", "s_portrait"], &["integrator"])?;
        let n = (f.buf[0].len() / 32) as u32;
        g.run(&lib, "bokeh_p", img.width(), img.height(), |e| { e.tex(0, &img); e.tex(1, &out); e.data(0, &[*u]); e.buf(1, &f.buf[0]); e.data(2, &[[n, 0, 0, 0]]) })?;
        Ok(out)
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.3);
        let pos = [0.05 - 0.07 * k, 0.0, 1.62 - 0.05 * k];
        Pose::look(pos, [0.015, -0.045, 0.0], 80.0).dof(2.2, 1.54 - 0.05 * k).handheld(t * 0.7, 0.12, 0.003, self.seed)
    }
}
