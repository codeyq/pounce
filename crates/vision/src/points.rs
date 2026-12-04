//! Points of things, frame by frame, kept as masks are (`mask::MaskTrack`): a column a point; the rows are its place (x, then y, 16 bits each, the higher half
//! first: from half a picture before the edge to half a picture behind it) and how much it counts.
use crate::mask::Mask;

pub const ROWS: u32 = 5;
pub fn put(m: &mut Mask, i: usize, p: [f32; 2], counts: f32) {
    let w = m.w as usize;
    for k in 0..2 {
        let v = (((p[k] + 0.5) / 2.0).clamp(0.0, 1.0) * 65535.0).round() as u16;
        m.v[2 * k * w + i] = (v >> 8) as u8;
        m.v[(2 * k + 1) * w + i] = v as u8
    }
    m.v[4 * w + i] = (counts.clamp(0.0, 1.0) * 255.0).round() as u8
}
pub fn get(m: &Mask, i: usize) -> ([f32; 2], f32) {
    let w = m.w as usize;
    let v = |r: usize| m.v[r * w + i] as u32;
    let of = |k: usize| ((v(2 * k) << 8 | v(2 * k + 1)) as f32 / 65535.0) * 2.0 - 0.5;
    ([of(0), of(1)], m.v[4 * w + i] as f32 / 255.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_come_back() {
        let mut m = Mask::empty(7, ROWS);
        for (i, p) in [[0.0, 1.0], [-0.4, 1.4], [0.123_45, 0.987_6], [0.5, 0.5]].into_iter().enumerate() {
            put(&mut m, i, p, 0.5);
            let (q, c) = get(&m, i);
            assert!((q[0] - p[0]).abs() < 2e-5 && (q[1] - p[1]).abs() < 2e-5 && (c - 0.5).abs() < 0.01, "{p:?} {q:?}")
        }
    }
}
