//! Monotone cubic (Fritsch–Carlson) curves through control points, baked to LUTs for the GPU.

/// Evaluate a curve at x. Points must be sorted by x. `identity` is returned when there are no points.
/// `periodic`: x wraps in 0..1 (hue curves).
pub fn eval_curve(pts: &[[f32; 2]], x: f32, periodic: bool, identity: f32) -> f32 {
    match pts.len() {
        0 => return identity,
        1 => return pts[0][1],
        _ => {}
    }
    if periodic {
        let n = pts.len();
        let mut v: Vec<[f32; 2]> = Vec::with_capacity(n + 4);
        for k in [n - 2, n - 1] {
            v.push([pts[k][0] - 1.0, pts[k][1]])
        }
        v.extend_from_slice(pts);
        for p in &pts[..2] {
            v.push([p[0] + 1.0, p[1]])
        }
        v.dedup_by(|b, a| b[0] - a[0] < 1e-5);
        return spline(&v, x.rem_euclid(1.0));
    }
    spline(pts, x)
}
fn spline(p: &[[f32; 2]], x: f32) -> f32 {
    let n = p.len();
    let slope = |i: usize| {
        let dx = (p[i + 1][0] - p[i][0]).max(1e-6);
        (p[i + 1][1] - p[i][1]) / dx
    };
    // tangents
    let tan = |i: usize| -> f32 {
        if i == 0 {
            return slope(0);
        }
        if i == n - 1 {
            return slope(n - 2);
        }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0.0 {
            return 0.0;
        }
        let (h0, h1) = (p[i][0] - p[i - 1][0], p[i + 1][0] - p[i][0]);
        let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
        (w1 + w2) / (w1 / a + w2 / b)
    };
    // linear extrapolation outside
    if x <= p[0][0] {
        return p[0][1] + (x - p[0][0]) * tan(0);
    }
    if x >= p[n - 1][0] {
        return p[n - 1][1] + (x - p[n - 1][0]) * tan(n - 1);
    }
    let i = p.partition_point(|q| q[0] <= x).clamp(1, n - 1) - 1;
    let h = (p[i + 1][0] - p[i][0]).max(1e-6);
    let t = (x - p[i][0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * p[i][1]
        + (t3 - 2.0 * t2 + t) * h * tan(i)
        + (-2.0 * t3 + 3.0 * t2) * p[i + 1][1]
        + (t3 - t2) * h * tan(i + 1)
}
/// n samples over x = 0..1 (periodic: n samples, wrap handled by the sampler).
pub fn bake_curve(pts: &[[f32; 2]], n: usize, periodic: bool, neutral: Option<f32>) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let x = if periodic { i as f32 / n as f32 } else { i as f32 / (n - 1) as f32 };
            eval_curve(pts, x, periodic, neutral.unwrap_or(x))
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monotone_and_interpolating() {
        let p = [[0.0, 0.0], [0.25, 0.1], [0.5, 0.6], [1.0, 1.0]];
        for q in p {
            assert!((eval_curve(&p, q[0], false, 0.0) - q[1]).abs() < 1e-5)
        }
        let v = bake_curve(&p, 1000, false, None);
        for w in v.windows(2) {
            assert!(w[1] >= w[0] - 1e-6)
        }
        assert_eq!(bake_curve(&[], 11, false, None)[5], 0.5);
        let h = [[0.1, 0.5], [0.3, 0.9], [0.8, 0.2]];
        assert!((eval_curve(&h, 0.0, true, 0.5) - eval_curve(&h, 0.99999, true, 0.5)).abs() < 1e-3);
    }
}
