//! Reads the number of a frame from a picture of the kit (`media/kit/Patterns/counter-*`) in the picture of the window: the strip along its top edge
//! (`pn_testgen::patterns`) has a white and a black cell, 24 bits of the number and 8 of a checksum.
use pn_base::Rect;

const CELLS: usize = 34;
/// `r` in points: where the whole picture (1920 x 1080) is; None: there is no such strip.
pub fn read(px: &[u8], wide: usize, scale: f32, r: Rect) -> Option<u32> {
    let (x0, y0, w) = ((r.x * scale) as f64, (r.y * scale) as f64, (r.w * scale) as f64);
    let cell = w * (1920 / CELLS) as f64 / 1920.0;
    let luma = |x: f64, y: f64| {
        let i = ((y0 + y) as usize * wide + (x0 + x) as usize) * 4;
        px.get(i..i + 3).map_or(0.0, |p| p.iter().map(|v| *v as f64).sum::<f64>())
    };
    let at = |i: usize| [0.36, 0.5, 0.64].iter().flat_map(|dy| [0.36, 0.5, 0.64].map(|dx| luma((i as f64 + dx) * cell, dy * cell))).sum::<f64>();
    let (hi, lo) = (at(0), at(1));
    if hi <= lo + 300.0 {
        return None;
    }
    let mid = 0.5 * (hi + lo);
    let bits = |from: usize, n: usize| (0..n).fold(0u32, |v, i| v << 1 | (at(from + i) > mid) as u32);
    let (n, k) = (bits(2, 24), bits(26, 8));
    let h = n.wrapping_mul(0x9E37_79B1);
    (k == ((h >> 24) ^ (h >> 11 & 0xff) ^ (n & 0xff)) & 0xff).then_some(n)
}
