use super::*;
use pn_gpu::*;

/// Dutch-style table in window light with drifting dust.
pub struct Still { seed: u32 }
impl Still { pub fn new(seed: u32) -> Still { Still { seed } } }
impl Scene for Still {
    fn shaders(&self) -> &'static [&'static str] { &["sdf", "s_still"] }
    fn frame(&mut self, g: &Gfx, t: f32, _o: &RenderOpts) -> Result<Frame> {
        let mut p = vec![[0f32; 4]; 4];
        p.push(tw("win", [1.55, 0.95, 0.30, 7.0]));
        p.push(tw("winsz", [0.55, 0.75, 1.0, 0.0]));
        p.push(tw("still", [t, 1.0, 0.0035, 1.0]));
        let mut b: Vec<[f32; 4]> = vec![];
        for i in 0..420 {
            let h = |k: i32| hash_f(i, k, self.seed);
            let life = 14.0 + 10.0 * h(9);
            let ph = (t / life + h(8)).fract();
            let x = -0.55 + 1.25 * h(1) + 0.05 * wobble(t * 0.14 + h(4) * 50.0, 3) + 0.02 * wobble(t * 0.6 + h(5) * 50.0, 4);
            let y = 0.02 + 0.50 * h(2) + 0.05 * wobble(t * 0.11 + h(6) * 50.0, 5) - 0.03 * ph;
            let z = -0.55 + 1.15 * h(3) + 0.05 * wobble(t * 0.13 + h(7) * 50.0, 6);
            let tw_ = 0.6 + 0.4 * wobble(t * 1.2 + h(10) * 50.0, 7);
            let fade = (ph * 8.0).min(1.0) * ((1.0 - ph) * 8.0).min(1.0);
            let a = 2.6e-9 * (0.25 + h(11) * h(11) * 2.2) * tw_.max(0.1) * fade * smoothstep(0.75, -0.3, y - 0.35 * x);
            b.push([x, y, z, 0.00010]);
            b.push([a * 1.0, a * 1.02, a * 1.08, 0.0]);
        }
        Ok(Frame { params: p, tex: vec![g.noise2()?, g.noise3()?], buf: vec![g.q.buffer_with(&b)] })
    }
    fn finish(&mut self, g: &Gfx, img: Tex, u: &FrameU, f: &Frame) -> Result<Tex> {
        let out = g.tex(img.width(), img.height(), img.format());
        let lib = g.lib(&["sdf", "s_still"], &["integrator"])?;
        let n = (f.buf[0].len() / 32) as u32;
        g.run(&lib, "motes", img.width(), img.height(), |e| { e.tex(0, &img); e.tex(1, &out); e.data(0, &[*u]); e.buf(1, &f.buf[0]); e.data(2, &[[n, 0, 0, 0]]) })?;
        Ok(out)
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.3);
        let pos = [0.10 - 0.16 * k, 0.335, 1.16 - 0.05 * k];
        Pose::look(pos, [-0.004, 0.085, -0.01], 62.0).dof(3.2, 1.13).gimbal(t, self.seed)
    }
}
