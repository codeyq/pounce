//! Curves in front of a table, one for each channel: a rising row of values over the codes from 0 to 1 (color-lut-export).
/// What a curve makes of a code, and the code that it makes this of.
pub fn bent(curve: &[[f32; 3]], k: usize, x: f32) -> f32 {
    let p = x.clamp(0.0, 1.0) * (curve.len() - 1) as f32;
    let i = (p as usize).min(curve.len() - 2);
    curve[i][k] + (curve[i + 1][k] - curve[i][k]) * (p - i as f32)
}
pub fn straight(curve: &[[f32; 3]], k: usize, y: f32) -> f32 {
    let i = curve.partition_point(|c| c[k] <= y).clamp(1, curve.len() - 1);
    let (a, b) = (curve[i - 1][k], curve[i][k]);
    (i as f32 - 1.0 + (y - a) / (b - a).max(1e-12)) / (curve.len() - 1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A code through a curve and back is the code, also where the curve is steep, nearly level, or has two values alone.
    #[test]
    fn a_code_goes_through_a_curve_and_back() {
        let m = 33;
        let bend = |i: usize, p: f32| (i as f32 / (m - 1) as f32).powf(p);
        let bowed: Vec<[f32; 3]> = (0..m).map(|i| [bend(i, 0.5), bend(i, 1.0), bend(i, 3.0)]).collect();
        for c in [bowed, vec![[0.0; 3], [1.0; 3]]] {
            for k in 0..3 {
                for i in 0..=200 {
                    let x = i as f32 / 200.0;
                    let y = bent(&c, k, x);
                    assert!((0.0..=1.0).contains(&y) && (straight(&c, k, y) - x).abs() < 1e-3, "{k} {x}: {y}, {}", straight(&c, k, y));
                }
            }
        }
    }
}
