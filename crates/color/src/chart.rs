//! Colour charts (color-chart): what their patches are, and the matrix that makes a camera's light of them that.
use crate::matrix::*;
use crate::space::Gamut;

#[path = "chart_sg.rs"]
mod sg;

/// A chart of patches in rows, the first at the top left of the chart as it is printed.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub id: String,
    pub cols: usize,
    /// CIE L*a*b* (D50, 2 degrees), row by row.
    pub lab: Vec<[f64; 3]>,
}
/// The 24 patches of the ColorChecker Classic as made from November 2014 on. Source: the maker's published values (X-Rite, "New color specifications for
/// ColorChecker SG and Classic Charts", CIE L*a*b*, D50, 2 degrees), from knowledge; checked in the test below against its published 8-bit sRGB values.
const CLASSIC: [[f64; 3]; 24] = [
    [37.54, 14.37, 14.92], [64.66, 19.27, 17.50], [49.32, -3.82, -22.54], [43.46, -12.74, 22.72], [54.94, 9.61, -24.79], [70.48, -32.26, -0.37],
    [62.73, 35.83, 56.50], [39.43, 10.75, -45.17], [50.57, 48.64, 16.67], [30.10, 22.54, -20.87], [71.77, -24.13, 58.19], [71.51, 18.24, 67.37],
    [28.37, 15.42, -49.80], [54.38, -39.72, 32.27], [42.43, 51.05, 28.62], [81.80, 2.67, 80.41], [50.63, 51.28, -14.12], [49.57, -29.71, -28.32],
    [95.19, -1.03, 2.93], [81.29, -0.57, 0.44], [66.89, -0.75, -0.06], [50.76, -0.13, 0.14], [35.63, -0.46, -0.48], [20.64, 0.07, -0.46],
];
/// The same chart as made before. Source: the same publication (the values before November 2014), from knowledge.
const CLASSIC_2005: [[f64; 3]; 24] = [
    [37.986, 13.555, 14.059], [65.711, 18.130, 17.810], [49.927, -4.880, -21.925], [43.139, -13.095, 21.905], [55.112, 8.844, -25.399], [70.719, -33.397, -0.199],
    [62.661, 36.067, 57.096], [40.020, 10.410, -45.964], [51.124, 48.239, 16.248], [30.325, 22.976, -21.587], [72.532, -23.709, 57.255], [71.941, 19.363, 67.857],
    [28.778, 14.179, -50.297], [55.261, -38.342, 31.370], [42.101, 53.378, 28.190], [81.733, 4.039, 79.819], [51.935, 49.986, -14.574], [51.038, -28.631, -28.638],
    [96.539, -0.425, 1.186], [81.257, -0.638, -0.335], [66.766, -0.734, -0.504], [50.867, -0.153, -0.270], [35.656, -0.421, -1.231], [20.461, -0.079, -0.973],
];
pub const CHARTS: [&str; 4] = ["colorchecker", "colorchecker_2005", "colorchecker_sg", "colorchecker_sg_2005"];
impl Chart {
    pub fn named(id: &str) -> Option<Chart> {
        let (cols, lab) = match id {
            "colorchecker" => (6, &CLASSIC[..]),
            "colorchecker_2005" => (6, &CLASSIC_2005[..]),
            "colorchecker_sg" => (14, &sg::SG[..]),
            "colorchecker_sg_2005" => (14, &sg::SG_2005[..]),
            _ => return None,
        };
        Some(Chart { id: id.into(), cols, lab: lab.to_vec() })
    }
    pub fn rows(&self) -> usize {
        self.lab.len().div_ceil(self.cols.max(1))
    }
    /// Patches that are grey.
    pub fn neutral(&self, k: usize) -> bool {
        self.lab[k][1].hypot(self.lab[k][2]) < 4.0
    }
    /// The light of the patches, linear RGB of `to` (a perfect white is 1), under a light whose white looks like `white`: grey patches are grey of that
    /// white.
    pub fn light(&self, to: Gamut, white: Xy) -> Vec<[f64; 3]> {
        let m = to.to_xyz().inverse().mul(&bradford(D50_XY, white));
        self.lab.iter().map(|c| m.apply(xyz(*c))).collect()
    }
}
/// D50 as graphic arts have it (ICC: 0.9642, 1, 0.8249).
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
const D50_XY: Xy = (0.9642 / 2.7891, 1.0 / 2.7891);
/// CIE L*a*b* (D50) -> XYZ.
fn xyz(c: [f64; 3]) -> [f64; 3] {
    let y = (c[0] + 16.0) / 116.0;
    let g = |t: f64| if t > 6.0 / 29.0 { t * t * t } else { (116.0 * t - 16.0) * 27.0 / 24389.0 };
    [D50[0] * g(y + c[1] / 500.0), g(y), D50[2] * g(y - c[2] / 200.0)]
}
/// Linear RGB of `from` -> CIE L*a*b* by the white that patches were made for.
pub fn lab(from: Gamut, white: Xy, c: [f64; 3]) -> [f64; 3] {
    let x = bradford(white, D50_XY).mul(&from.to_xyz()).apply(c);
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let f: [f64; 3] = std::array::from_fn(|i| f(x[i] / D50[i]));
    [116.0 * f[1] - 16.0, 500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2])]
}
/// The matrix that makes `seen` (linear RGB) `want`, as near as one can: differences count against how bright a patch is, and grey ones four times (they are
/// what is seen first). None: the patches do not say it (all alike, or clipped).
pub fn solve(seen: &[[f64; 3]], want: &[[f64; 3]], grey: impl Fn(usize) -> bool) -> Option<Mat3> {
    let usable = |k: &usize| seen[*k].iter().all(|v| v.is_finite()) && want[*k].iter().all(|v| v.is_finite());
    let used: Vec<usize> = (0..seen.len().min(want.len())).filter(usable).collect();
    if used.len() < 6 {
        return None;
    }
    let mut a = [0.0; 9];
    let mut b = [0.0; 9];
    for k in used {
        let top = want[k][0].max(want[k][1]).max(want[k][2]).max(0.0);
        let w = (if grey(k) { 4.0 } else { 1.0 }) / (top + 0.02).powi(2);
        for i in 0..3 {
            for j in 0..3 {
                a[i * 3 + j] += w * seen[k][i] * seen[k][j];
                b[i * 3 + j] += w * want[k][i] * seen[k][j]
            }
        }
    }
    let size: f64 = a[0] + a[4] + a[8];
    let det = a[0] * (a[4] * a[8] - a[5] * a[7]) - a[1] * (a[3] * a[8] - a[5] * a[6]) + a[2] * (a[3] * a[7] - a[4] * a[6]);
    if size.is_nan() || size <= 0.0 || det.abs() < 1e-9 * size.powi(3) {
        return None;
    }
    let m = Mat3(b).mul(&Mat3(a).inverse());
    m.0.iter().all(|v| v.is_finite()).then_some(m)
}
/// A map of the plane (row by row) that takes the corners (0, 0), (1, 0), (1, 1), (0, 1) to these.
pub fn homography(q: [[f64; 2]; 4]) -> Option<[f64; 9]> {
    let [a, b, c, d] = q;
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let (dx1, dx2, dy1, dy2) = (b[0] - c[0], d[0] - c[0], b[1] - c[1], d[1] - c[1]);
    let den = dx1 * dy2 - dx2 * dy1;
    if den.abs() < 1e-12 {
        return None;
    }
    let (g, h) = ((sx * dy2 - dx2 * sy) / den, (dx1 * sy - sx * dy1) / den);
    Some([b[0] - a[0] + g * b[0], d[0] - a[0] + h * d[0], a[0], b[1] - a[1] + g * b[1], d[1] - a[1] + h * d[1], a[1], g, h, 1.0])
}
pub fn through(h: &[f64; 9], p: [f64; 2]) -> [f64; 2] {
    let w = h[6] * p[0] + h[7] * p[1] + h[8];
    [(h[0] * p[0] + h[1] * p[1] + h[2]) / w, (h[3] * p[0] + h[4] * p[1] + h[5]) / w]
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The published sRGB numbers of the same chart (X-Rite, 8 bits) are about what its Lab values come to: two tables that were made apart (by other ways from D50
    /// to D65: 3.3 codes in the mean, 12 at most but for the red of what lies at the edge of sRGB).
    #[test]
    fn the_patches_are_those_that_are_published() {
        const SRGB: [[u8; 3]; 24] = [
            [115, 82, 68], [194, 150, 130], [98, 122, 157], [87, 108, 67], [133, 128, 177], [103, 189, 170], [214, 126, 44], [80, 91, 166], [193, 90, 99], [94, 60, 108], [157, 188, 64], [224, 163, 46],
            [56, 61, 150], [70, 148, 73], [175, 54, 60], [231, 199, 31], [187, 86, 149], [8, 133, 161], [243, 243, 242], [200, 200, 200], [160, 160, 160], [122, 122, 121], [85, 85, 85], [52, 52, 52],
        ];
        let c = Chart::named("colorchecker_2005").unwrap();
        let mut all = 0.0;
        for (k, l) in c.light(Gamut::Rec709, D65).iter().enumerate() {
            for i in 0..3 {
                let code = crate::Transfer::Srgb.encode(l[i].max(0.0)) * 255.0;
                let d = (code - SRGB[k][i] as f64).abs();
                all += d / 72.0;
                assert!(d < if i == 0 && (k == 12 || k == 17) { 21.0 } else { 12.5 }, "{k} {i}: {code} {}", SRGB[k][i]);
            }
        }
        assert!(all < 3.5, "{all}");
        let new = Chart::named("colorchecker").unwrap();
        assert!((0..24).all(|k| (0..3).all(|i| (new.lab[k][i] - c.lab[k][i]).abs() < 3.0)) && new.rows() == 4);
        // there and back
        for (k, l) in new.light(Gamut::Rec2020, D65).iter().enumerate() {
            let b = lab(Gamut::Rec2020, D65, *l);
            assert!((0..3).all(|i| (b[i] - new.lab[k][i]).abs() < 1e-9));
        }
        assert_eq!((0..24).filter(|k| new.neutral(*k)).count(), 6);
    }
    #[test]
    fn a_matrix_is_found() {
        let c = Chart::named("colorchecker").unwrap();
        let want = c.light(Gamut::Rec2020, D65);
        let m = Mat3([0.7, 0.2, 0.1, 0.05, 0.6, 0.02, 0.0, 0.15, 0.9]);
        let seen: Vec<_> = want.iter().map(|v| m.apply(*v)).collect();
        let back = solve(&seen, &want, |k| c.neutral(k)).unwrap();
        assert!(back.mul(&m).0.iter().zip(Mat3::ID.0).all(|(a, b)| (a - b).abs() < 1e-9));
        assert!(solve(&[[0.5; 3]; 24], &want, |_| false).is_none() && solve(&seen[..4], &want, |_| false).is_none());
        let q = [[0.1, 0.2], [0.9, 0.1], [0.8, 0.9], [0.2, 0.7]];
        let h = homography(q).unwrap();
        for (p, w) in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].into_iter().zip(q) {
            let g = through(&h, p);
            assert!((g[0] - w[0]).abs() < 1e-12 && (g[1] - w[1]).abs() < 1e-12);
        }
        assert!(homography([[0.0, 0.0]; 4]).is_none());
    }
}
