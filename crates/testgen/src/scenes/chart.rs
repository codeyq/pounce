use super::*;
use pn_color::{Gamut, bradford, D65};

/// ColorChecker Classic (after November 2014), CIE L*a*b* under D50.
pub const CHECKER_LAB: [[f64; 3]; 24] = [
    [37.54, 14.37, 14.92], [64.66, 19.27, 17.50], [49.32, -3.82, -22.54], [43.46, -12.74, 22.72], [54.94, 9.61, -24.79], [70.48, -32.26, -0.37],
    [62.73, 35.83, 56.50], [39.43, 10.75, -45.17], [50.57, 48.64, 16.67], [30.10, 22.54, -20.87], [71.77, -24.13, 58.19], [71.51, 18.24, 67.37],
    [28.37, 15.42, -49.80], [54.38, -39.72, 32.27], [42.43, 51.05, 28.62], [81.80, 2.67, 80.41], [50.63, 51.28, -14.12], [49.57, -29.71, -28.32],
    [95.19, -1.03, 2.93], [81.29, -0.57, 0.44], [66.89, -0.75, -0.06], [50.76, -0.13, 0.14], [35.63, -0.46, -0.48], [20.64, 0.07, -0.46],
];
/// Reflectances in linear Rec.2020 adapted to D65.
pub fn checker_rec2020() -> [[f64; 3]; 24] {
    let w = [0.96422, 1.0, 0.82521];
    let d50 = (0.34567, 0.35850);
    let m = Gamut::Rec2020.to_xyz().inverse().mul(&bradford(d50, D65));
    CHECKER_LAB.map(|[l, a, b]| {
        let fy = (l + 16.0) / 116.0;
        let f = |t: f64| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0) };
        m.apply([w[0] * f(fy + a / 500.0), w[1] * f(fy), w[2] * f(fy - b / 200.0)])
    })
}
pub struct Chart { seed: u32 }
impl Chart { pub fn new(seed: u32) -> Chart { Chart { seed } } }
const KEY: V3 = [-2.4, 2.9, 3.0];
const FILL: V3 = [2.7, 2.0, 3.3];
impl Scene for Chart {
    fn shaders(&self) -> &'static [&'static str] { &["s_chart"] }
    fn frame(&mut self, _g: &Gfx, _t: f32, _o: &RenderOpts) -> Result<Frame> {
        let mut p = vec![[0f32; 4]; 30];
        for (i, c) in checker_rec2020().iter().enumerate() { p[4 + i] = [c[0] as f32, c[1] as f32, c[2] as f32, 0.0] }
        // irradiance at the board centre from each soft box per unit radiance, so that 18 % grey renders at 0.18
        let bc = [0.0, 1.35, 0.0];
        let e = |c: V3, hw: f32, hh: f32| {
            let n = norm(sub(bc, c));
            let r = norm(cross([0., 1., 0.], n));
            let u = cross(n, r);
            let mut s = 0.0;
            for j in 0..32 { for i in 0..32 {
                let (a, b) = ((i as f32 + 0.5) / 16.0 - 1.0, (j as f32 + 0.5) / 16.0 - 1.0);
                let l = sub(add(add(c, mul(r, a * hw)), mul(u, b * hh)), bc);
                let d = len(l);
                let l = mul(l, 1.0 / d);
                s += l[2].max(0.0) * (-dot(l, n)).max(0.0) / (d * d);
            } }
            s * 4.0 * hw * hh / 1024.0
        };
        let (ek, ef) = (e(KEY, 0.75, 0.75), e(FILL, 0.5, 0.9));
        let k = std::f32::consts::PI * 0.98;
        p[28] = [KEY[0], KEY[1], KEY[2], 0.62 * k / ek];
        p[29] = [FILL[0], FILL[1], FILL[2], 0.38 * k / ef];
        Ok(Frame { params: p, ..Default::default() })
    }
    fn pose(&self, t: f32, dur: f32) -> Pose {
        let z = lerp(3.95, 3.80, ease(t / dur.max(0.1)));
        Pose::look([0.06, 1.38, z], [0.0, 1.345, 0.0], 50.0).dof(4.0, z).handheld(t, 0.22, 0.008, self.seed)
    }
}

/// World positions of the measurable patches: 24 colour-checker patches (row major) then 21 transmissive wedge steps (bright to dark).
pub fn patch_points() -> Vec<V3> {
    let mut v = vec![];
    for r in 0..4 { for c in 0..6 { v.push([-0.80 + 0.78 * (c as f32 + 0.5) / 6.0, 1.35 + 0.40 - 0.52 * (r as f32 + 0.5) / 4.0, 0.0]) } }
    for k in 0..21 { v.push([-0.80 + 1.63 * (k as f32 + 0.5) / 21.0, 1.35 - 0.22 - 0.08, 0.0]) }
    v
}
/// Linear value of a wedge step.
pub fn wedge(k: usize) -> f32 { 0.18 * 2f32.powi(6 - k as i32) }
