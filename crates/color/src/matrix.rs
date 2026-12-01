//! 3x3 color matrices (row-major f64).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Mat3(pub [f64; 9]);
impl Mat3 {
    pub const ID: Mat3 = Mat3([1., 0., 0., 0., 1., 0., 0., 0., 1.]);
    pub fn diag(a: f64, b: f64, c: f64) -> Mat3 {
        Mat3([a, 0., 0., 0., b, 0., 0., 0., c])
    }
    pub fn mul(&self, o: &Mat3) -> Mat3 {
        let mut r = [0.0; 9];
        for i in 0..3 {
            for j in 0..3 {
                r[i * 3 + j] = (0..3).map(|k| self.0[i * 3 + k] * o.0[k * 3 + j]).sum()
            }
        }
        Mat3(r)
    }
    pub fn apply(&self, v: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| self.0[i * 3] * v[0] + self.0[i * 3 + 1] * v[1] + self.0[i * 3 + 2] * v[2])
    }
    pub fn inverse(&self) -> Mat3 {
        let a = &self.0;
        let c = [a[4] * a[8] - a[5] * a[7], a[5] * a[6] - a[3] * a[8], a[3] * a[7] - a[4] * a[6]];
        let det = a[0] * c[0] + a[1] * c[1] + a[2] * c[2];
        let d = 1.0 / det;
        Mat3([
            c[0] * d,
            (a[2] * a[7] - a[1] * a[8]) * d,
            (a[1] * a[5] - a[2] * a[4]) * d,
            c[1] * d,
            (a[0] * a[8] - a[2] * a[6]) * d,
            (a[2] * a[3] - a[0] * a[5]) * d,
            c[2] * d,
            (a[1] * a[6] - a[0] * a[7]) * d,
            (a[0] * a[4] - a[1] * a[3]) * d,
        ])
    }
    /// Column-major 4-float-aligned columns for a Metal float3x3 constant.
    pub fn msl(&self) -> [[f32; 4]; 3] {
        std::array::from_fn(|c| [self.0[c] as f32, self.0[3 + c] as f32, self.0[6 + c] as f32, 0.0])
    }
    pub fn row(&self, i: usize) -> [f64; 3] {
        [self.0[i * 3], self.0[i * 3 + 1], self.0[i * 3 + 2]]
    }
}
pub type Xy = (f64, f64);
pub const D65: Xy = (0.3127, 0.3290);
/// ACES white.
pub const D60: Xy = (0.32168, 0.33767);
pub const DCI: Xy = (0.314, 0.351);
pub fn white_xyz(w: Xy) -> [f64; 3] {
    [w.0 / w.1, 1.0, (1.0 - w.0 - w.1) / w.1]
}
pub fn rgb_to_xyz(r: Xy, g: Xy, b: Xy, w: Xy) -> Mat3 {
    let col = |p: Xy| [p.0 / p.1, 1.0, (1.0 - p.0 - p.1) / p.1];
    let (cr, cg, cb) = (col(r), col(g), col(b));
    let m = Mat3([cr[0], cg[0], cb[0], cr[1], cg[1], cb[1], cr[2], cg[2], cb[2]]);
    let s = m.inverse().apply(white_xyz(w));
    m.mul(&Mat3::diag(s[0], s[1], s[2]))
}
const BRADFORD: Mat3 = Mat3([0.8951, 0.2664, -0.1614, -0.7502, 1.7135, 0.0367, 0.0389, -0.0685, 1.0296]);
const CAT02: Mat3 = Mat3([0.7328, 0.4296, -0.1624, -0.7036, 1.6975, 0.0061, 0.0030, 0.0136, 0.9834]);
fn cat(m: &Mat3, from: Xy, to: Xy) -> Mat3 {
    if from == to {
        return Mat3::ID;
    }
    let (a, b) = (m.apply(white_xyz(from)), m.apply(white_xyz(to)));
    m.inverse().mul(&Mat3::diag(b[0] / a[0], b[1] / a[1], b[2] / a[2])).mul(m)
}
pub fn bradford(from: Xy, to: Xy) -> Mat3 {
    cat(&BRADFORD, from, to)
}
pub fn cat02(from: Xy, to: Xy) -> Mat3 {
    cat(&CAT02, from, to)
}
/// The white of a light by its correlated colour temperature: daylight (CIE 15) down to 4357 K, black bodies up to 3697 K (Kim 2002). The two lines are 0.0027 apart
/// in u'v' of 1960 at 4000 K: between, within 20.5 mired of it, one goes over into the other.
pub fn cct_xy(k: f64) -> Xy {
    let k = k.clamp(1667.0, 25000.0);
    // of daylight
    let w = ((250.0 + 20.5 - 1e6 / k) / 41.0).clamp(0.0, 1.0);
    let w = w * w * (3.0 - 2.0 * w);
    if w == 1.0 {
        return daylight(k);
    }
    let (p, d) = (planck(k), daylight(k));
    if w == 0.0 { p } else { (p.0 + (d.0 - p.0) * w, p.1 + (d.1 - p.1) * w) }
}
fn daylight(k: f64) -> Xy {
    let t = 1e3 / k;
    let x = if k <= 7000.0 {
        0.244063 + 0.09911 * t + 2.9678 * t * t - 4.6070 * t * t * t
    } else {
        0.237040 + 0.24748 * t + 1.9018 * t * t - 2.0064 * t * t * t
    };
    (x, -3.0 * x * x + 2.870 * x - 0.275)
}
fn planck(k: f64) -> Xy {
    let t = 1e3 / k;
    let x = if k <= 4000.0 {
        -0.2661239 * t * t * t - 0.2343589 * t * t + 0.8776956 * t + 0.179910
    } else {
        -3.0258469 * t * t * t + 2.1070379 * t * t + 0.2226347 * t + 0.240390
    };
    let y = if k <= 2222.0 {
        -1.1063814 * x * x * x - 1.34811020 * x * x + 2.18555832 * x - 0.20219683
    } else if k <= 4000.0 {
        -0.9549476 * x * x * x - 1.37418593 * x * x + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x * x * x - 5.87338670 * x * x + 3.75112997 * x - 0.37001483
    };
    (x, y)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn uv((x, y): Xy) -> (f64, f64) {
        let s = -2.0 * x + 12.0 * y + 3.0;
        (4.0 * x / s, 6.0 * y / s)
    }
    /// The white of a light moves evenly with its temperature: nowhere does it jump or turn, and it is daylight from 4372 K on (the end of the scale of a node's
    /// temperature) and a black body up to 3690 K.
    #[test]
    fn whites_of_lights_are_one_line() {
        let step = 0.05;
        let at = |i: usize| uv(cct_xy(1e6 / (40.0 + step * i as f64)));
        let mut turned = 0.0f64;
        for i in 2..11_190 {
            let (a, b, c) = (at(i - 2), at(i - 1), at(i));
            let (far, (p, q)) = ((c.0 - b.0).hypot(c.1 - b.1), ((b.1 - a.1).atan2(b.0 - a.0), (c.1 - b.1).atan2(c.0 - b.0)));
            assert!(far < 4e-5 && c.0 > b.0, "{} mired: {far:e} in {step}", 40.0 + step * i as f64);
            turned = turned.max((q - p).abs());
        }
        // (the pieces of Kim's formula meet to 3e-6 at 2222 K, a sixth of a step)
        assert!(turned < 0.2, "{turned}");
        for k in [4372.0, 5000.0, 6504.0, 7000.0, 12_700.0] {
            let t = 1e3 / k;
            let x = if k <= 7000.0 { 0.244063 + 0.09911 * t + 2.9678 * t * t - 4.6070 * t * t * t } else { 0.237040 + 0.24748 * t + 1.9018 * t * t - 2.0064 * t * t * t };
            assert!(cct_xy(k) == (x, -3.0 * x * x + 2.870 * x - 0.275), "{k} K is daylight, to the bit");
        }
        for k in [1700.0f64, 2000.0, 2300.0, 2856.0, 3200.0, 3690.0] {
            let t = 1e3 / k;
            let x = -0.2661239 * t * t * t - 0.2343589 * t * t + 0.8776956 * t + 0.179910;
            let y = if k <= 2222.0 { -1.1063814 * x * x * x - 1.34811020 * x * x + 2.18555832 * x - 0.20219683 } else { -0.9549476 * x * x * x - 1.37418593 * x * x + 2.09137015 * x - 0.16748867 };
            assert!(cct_xy(k) == (x, y), "{k} K is a black body, to the bit");
        }
    }
    #[test]
    fn bt709_matrix() {
        let m = rgb_to_xyz((0.64, 0.33), (0.30, 0.60), (0.15, 0.06), D65);
        for (a, b) in m.0.iter().zip([0.4123908, 0.3575843, 0.1804808, 0.2126390, 0.7151687, 0.0721923, 0.0193308, 0.1191948, 0.9505322]) {
            assert!((a - b).abs() < 1e-6)
        }
        let i = m.mul(&m.inverse());
        for k in 0..9 {
            assert!((i.0[k] - Mat3::ID.0[k]).abs() < 1e-12)
        }
        let b = bradford(D65, D60).mul(&bradford(D60, D65));
        for k in 0..9 {
            assert!((b.0[k] - Mat3::ID.0[k]).abs() < 1e-12)
        }
    }
}
