use super::*;
use pn_gpu::*;

/// Rainy shopping street at night, camera near the wet asphalt with a fast lens.
pub struct City { seed: u32 }
impl City { pub fn new(seed: u32) -> City { City { seed } } }
fn bb(k: f32) -> [f32; 3] {
    let m = pn_color::Gamut::Rec2020.to_xyz().inverse();
    let (x, y) = pn_color::cct_xy(k as f64);
    m.apply([x / y, 1.0, (1.0 - x - y) / y]).map(|v| v.max(0.0) as f32)
}
fn neon(h: f32) -> [f32; 3] {
    const P: [[f64; 3]; 7] = [[1.0, 0.10, 0.22], [0.06, 0.55, 1.0], [1.0, 0.36, 0.05], [0.75, 0.10, 1.0], [0.05, 0.95, 0.75], [1.0, 0.80, 0.55], [0.25, 1.0, 0.25]];
    pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020).apply(P[(h * 6.999) as usize]).map(|v| v as f32)
}
const WX: f32 = 5.2;
/// Lamps: (position, flux colour). The first 24 also light the road.
fn bulbs(seed: u32, t: f32, car: f32, tail: f32) -> Vec<[f32; 4]> {
    let mut o: Vec<([f32; 3], [f32; 3])> = vec![];
    let sc = |c: [f32; 3], k: f32| c.map(|v| v * k);
    let on = if car > 2.5 { 60.0 } else { 0.0 };
    for s in [-0.72f32, 0.72] { o.push(([-1.7 + s, 0.68, car], [on, on * 0.96, on * 0.90])) }
    for s in [-0.70f32, 0.70] { o.push(([1.9 + s, 0.85, tail], sc(neon(0.0), 15.0))) }
    for k in 0..16 { o.push(([if k % 2 == 1 { WX - 1.1 } else { 1.1 - WX }, 5.6, 8.0 + k as f32 * 6.2], sc(bb(2900.0), 30.0))) }
    for k in 0..4 { let ph = (t * 0.06 + (k / 2) as f32 * 0.31).fract(); o.push(([if k % 2 == 1 { 3.4 } else { -3.4 }, 4.6, 34.0 + 26.0 * (k / 2) as f32], if ph < 0.5 { [0.5, 9.0, 4.5] } else { [11.0, 0.6, 0.3] })) }
    // fairy lights along the eaves, lantern strings across the street
    for k in 0..58 { let u = k as f32 / 57.0; let sag = (u * 6.0).fract(); o.push(([if k % 2 == 1 { WX - 0.4 } else { 0.4 - WX }, 3.15 - 1.1 * sag * (1.0 - sag), 7.0 + 36.0 * u], sc(bb(2500.0), 1.6 + 1.6 * hash_f(k, 3, seed)))) }
    for (j, z) in [11.0f32, 18.0, 27.0, 40.0, 58.0].iter().enumerate() {
        for k in 0..9 { let u = k as f32 / 8.0; let x = (u - 0.5) * 2.0 * (WX - 0.5); let sway = 0.05 * (t * 1.1 + k as f32 + j as f32 * 2.0).sin(); o.push(([x + sway, 4.9 - 1.5 * (u * (1.0 - u)) * 4.0 * 0.6, *z], sc(if j % 2 == 0 { neon(0.36) } else { bb(2300.0) }, 5.0 + 4.0 * hash_f(k, j as i32, seed ^ 9)))) }
    }
    for i in 0..44 {
        let (h, g, f) = (hash_f(i, 3, seed ^ 21), hash_f(i, 9, seed ^ 22), hash_f(i, 5, seed ^ 23));
        let y = 0.6 + 9.0 * g * g;
        let mut c = sc(if f < 0.5 { bb(2300.0 + 4200.0 * h) } else { neon(hash_f(i, 7, seed)) }, 10.0 + 60.0 * hash_f(i, 11, seed).powi(2));
        if hash_f(i, (t * 0.8 + h * 5.0) as i32, seed ^ 77) < 0.06 { c = sc(c, 0.2) }
        o.push(([(h * 2.0 - 1.0) * 7.0, y, 55.0 + 120.0 * f], c));
    }
    o.into_iter().flat_map(|(p, c)| [[p[0], p[1], p[2], 0.0], [c[0], c[1], c[2], 0.0]]).collect()
}
impl Scene for City {
    fn shaders(&self) -> &'static [&'static str] { &["sdf", "s_city"] }
    fn frame(&mut self, g: &Gfx, t: f32, _o: &RenderOpts) -> Result<Frame> {
        let mut p = vec![[0f32; 4]; 4];
        let (car, tail) = (46.0 - 4.6 * t, 14.0 + 3.6 * t);
        p.push(tw("env", [t + 3.0, 0.55, 0.9, 0.012]));
        p.push([car, tail, 0.0, 0.0]);
        let w = |x: f32, z: f32, v: f32, ph: f32, umb: bool| { let d = if v > 0.0 { 1.0 } else { -1.0 }; [x, z + v * t, ph + t * 5.2, d * if umb { 2.0 } else { 1.0 }] };
        p.push(w(1.15, 13.0, -0.95, 0.4, true));
        p.push(w(-2.9, 10.5, 1.0, 1.7, true));
        p.push(w(2.9, 19.0, -1.1, 2.6, false));
        p.push(w(-0.9, 25.0, 0.9, 4.0, true));
        let b = bulbs(self.seed, t, car, tail);
        Ok(Frame { params: p, tex: vec![g.noise2()?, g.noise3()?], buf: vec![g.q.buffer_with(&b)] })
    }
    fn finish(&mut self, g: &Gfx, img: Tex, u: &FrameU, f: &Frame) -> Result<Tex> {
        let out = g.tex(img.width(), img.height(), img.format());
        let lib = g.lib(&["sdf", "s_city"], &["integrator"])?;
        let n = (f.buf[0].len() / 32) as u32;
        g.run(&lib, "bokeh", img.width(), img.height(), |e| { e.tex(0, &img); e.tex(1, &out); e.tex(2, &f.tex[0]); e.data(0, &[*u]); e.buf(1, &f.buf[0]); e.data(2, &[[n, 0, 0, 0]]) })?;
        Ok(out)
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let k = glide(t / dur.max(0.1), 0.25);
        let pos = [0.55 - 0.75 * k, 0.40 + 0.04 * k, 0.15 * k];
        Pose::look(pos, add(pos, dir_deg(0.8 + 1.6 * k, 3.9)), 60.0).dof(1.5, 3.4).gimbal(t, self.seed)
    }
}
