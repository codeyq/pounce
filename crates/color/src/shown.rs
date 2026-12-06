//! Pictures that were made for a display, as light of a scene: that which a rendering makes into them again. They can be graded then as what a camera saw.
use crate::*;

/// Display white has no light of its own: it is taken for this much (18 % grey is 0.18), about what a camera that clips leaves of it.
pub const WHITE: f64 = 12.0;
impl DrtParams {
    /// The light (linear, node RGB) that this rendering shows as `shown` (linear, 1 = peak), tried out from the way back of each channel by itself. What the rendering
    /// does not show has the light of what is next to it.
    pub fn light_of(&self, shown: [f64; 3]) -> [f64; 3] {
        let top = self.render([WHITE; 3]);
        // what is seen, in steps that are seen
        let seen = |l: [f64; 3]| l.map(|v| (v.max(0.0) + 2e-4).powf(1.0 / 2.4));
        let back = self.to_display.inverse();
        let want: [f64; 3] = std::array::from_fn(|c| shown[c].clamp(0.0, top[c]));
        let goal = seen(want);
        // in cube roots of the channels of the display: the purest colours of a display have less than nothing of one
        let light = |s: [f64; 3]| back.apply(s.map(|x| x * (x * x + 0.01)));
        let off = |s: [f64; 3]| -> ([f64; 3], f64) {
            let g = seen(self.render(light(s)));
            let e = std::array::from_fn(|c| goal[c] - g[c]);
            (e, e.iter().map(|x: &f64| x * x).sum())
        };
        let mut s: [f64; 3] = want.map(|v| self.ts.inv(v * self.peak).clamp(0.0, 4.0 * WHITE).cbrt());
        let (mut e, mut far) = off(s);
        let mut damp = 1e-4;
        for _ in 0..24 {
            if far < 1e-9 {
                break;
            }
            const D: f64 = 1e-3;
            let j: [[f64; 3]; 3] = std::array::from_fn(|k| {
                let mut x = s;
                x[k] += D;
                let y = off(x).0;
                std::array::from_fn(|r| (e[r] - y[r]) / D)
            });
            // least squares, held near to where it is
            let mut a = Mat3(std::array::from_fn(|i| (0..3).map(|r| j[i / 3][r] * j[i % 3][r]).sum::<f64>()));
            (0..3).for_each(|i| a.0[i * 4] += damp + 1e-7);
            let step = a.inverse().apply(std::array::from_fn(|k| (0..3).map(|r| j[k][r] * e[r]).sum::<f64>()));
            let next: [f64; 3] = std::array::from_fn(|k| (s[k] + step[k].clamp(-0.4, 0.4)).clamp(-2.0, 4.0));
            let (f, d) = off(next);
            if d < far {
                (s, e, far) = (next, f, d);
                damp *= 0.2
            } else {
                damp = (damp * 10.0).max(1e-5)
            }
        }
        light(s)
    }
}
/// Codes of DaVinci Intermediate for codes of sRGB: what Pounce's own rendering shows as them.
pub fn as_light() -> impl Fn([f32; 3]) -> [f32; 3] + Sync {
    let to = space("davinci-intermediate");
    let p = DrtParams::new(Drt::Pounce, to.gamut, space("rec709-g24"), 100.0);
    move |v| p.light_of(v.map(|x| Transfer::Srgb.decode(x as f64))).map(|x| to.tf.encode(x) as f32)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Whatever the rendering shows it shows again, when the light of that picture is rendered: greys within half a step of 8 bits, colours within two.
    #[test]
    fn a_picture_is_the_same_again() {
        let di = space("davinci-intermediate");
        let p = DrtParams::new(Drt::Pounce, di.gamut, space("rec709-g24"), 100.0);
        let f = as_light();
        let code = |l: [f64; 3]| p.render(l).map(|x| Transfer::Srgb.encode(x) as f32);
        let mut most = (0f32, [0.0; 3]);
        for i in 0..8 * 7 * 7 {
            // light of Rec.709: how bright, how colourful each way
            let y = 0.18 * ((i % 8) as f64 - 5.0 + 0.4).exp2() * 2.0;
            let k = [i / 8 % 7, i / 56].map(|k| (k as f64 - 3.0) / 3.5);
            let l = Gamut::Rec709.to(di.gamut).apply([y * (1.0 + k[0]), y, y * (1.0 + k[1])]);
            let want = code(l);
            let back = code(f(want).map(|x| di.tf.decode(x as f64)));
            let e = (0..3).map(|c| (back[c] - want[c]).abs()).fold(0.0, f32::max) * 255.0;
            assert!(e < 0.5 || k != [0.0; 2], "{want:?} {back:?}");
            if e > most.0 {
                most = (e, want)
            }
        }
        println!("{most:?}");
        assert!(most.0 < 2.0, "{most:?}");
    }
}
