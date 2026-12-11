//! What an audio spectrum shows: how loud the bands of a sound are, step by step. It is kept as letters beside the parameters of its clip, under a name that no schema has: nobody types it.
pub const ID: &str = "spectrum";
pub const KEPT: &str = "levels";
pub const BANDS: usize = 32;
/// Steps a second.
pub const RATE: f64 = 24.0;
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Levels from 0 to 1.
pub fn written(v: &[[f32; BANDS]]) -> String {
    v.iter().flatten().map(|x| LETTERS[(x.clamp(0.0, 1.0) * 63.0).round() as usize] as char).collect()
}
fn step(text: &[u8], i: i64) -> Option<[f32; BANDS]> {
    let at = usize::try_from(i).ok()?.checked_mul(BANDS)?;
    let t = text.get(at..at.checked_add(BANDS)?)?;
    let of = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'-' => 62,
        b'_' => 63,
        _ => 0,
    };
    Some(std::array::from_fn(|k| of(t[k]) as f32 / 63.0))
}
/// The bands at a second of the clip, the lowest first; none before and after what is known.
pub fn at(text: &str, secs: f64) -> [f32; BANDS] {
    let x = secs * RATE;
    if !x.is_finite() {
        return [0.0; BANDS];
    }
    let (i, k) = (x.floor() as i64, x.fract().rem_euclid(1.0) as f32);
    let of = |i| step(text.as_bytes(), i).unwrap_or([0.0; BANDS]);
    let (a, b) = (of(i), of(i.saturating_add(1)));
    std::array::from_fn(|n| a[n] + (b[n] - a[n]) * k)
}
/// As many bars as wanted, between the bands.
pub fn bars(v: &[f32; BANDS], n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let x = ((i as f32 + 0.5) / n as f32 * BANDS as f32 - 0.5).clamp(0.0, (BANDS - 1) as f32);
            let (a, k) = (x as usize, x.fract());
            v[a] + (v[(a + 1).min(BANDS - 1)] - v[a]) * k
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_written_is_read() {
        let v: Vec<[f32; BANDS]> = (0..48).map(|i| std::array::from_fn(|k| ((i * 7 + k * 3) % 64) as f32 / 63.0)).collect();
        let t = written(&v);
        assert_eq!(t.len(), 48 * BANDS);
        for (i, x) in v.iter().enumerate() {
            let y = at(&t, i as f64 / RATE);
            assert!((0..BANDS).all(|k| (x[k] - y[k]).abs() < 1e-3), "{i}");
        }
        // half way, outside of it, what was damaged
        let y = at(&t, 0.5 / RATE);
        assert!((0..BANDS).all(|k| (y[k] - 0.5 * (v[0][k] + v[1][k])).abs() < 1e-3));
        for s in [-5.0, 2.1, 1e300, f64::NAN, f64::NEG_INFINITY] {
            assert_eq!(at(&t, s), [0.0; BANDS], "{s}");
        }
        assert_eq!(at("é!", 0.0), [0.0; BANDS]);
        // more and fewer bars
        assert_eq!(bars(&v[1], BANDS), v[1].to_vec());
        assert!(bars(&[0.5; BANDS], 128) == vec![0.5; 128] && bars(&[0.5; BANDS], 4) == vec![0.5; 4]);
    }
}
