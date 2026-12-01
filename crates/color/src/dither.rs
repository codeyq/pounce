//! Rounding without bands: a 64×64 tile of blue noise (void and cluster, sigma 1.5; every rank 0..4096 once, so its mean is exact).
//! The noise is uniform over ±½ code: the mean of rounded neighbours is the value itself, and a value that is a code stays that code.

pub const SIDE: usize = 64;
static RANKS: &[u8; SIDE * SIDE * 2] = include_bytes!("blue64.bin");
/// Rank of a tile pixel.
pub fn rank(x: usize, y: usize) -> u16 {
    let i = ((y % SIDE) * SIDE + x % SIDE) * 2;
    u16::from_le_bytes([RANKS[i], RANKS[i + 1]])
}
/// Noise of a pixel, within ±½.
pub fn noise(x: usize, y: usize) -> f32 {
    ((rank(x, y) as f32 + 0.5) / (SIDE * SIDE) as f32 - 0.5) * 0.998
}
/// A component (0..1) as a code 0..`max`. `c` sets the components of a pixel apart.
pub fn quantize(v: f32, max: f32, x: usize, y: usize, c: usize) -> f32 {
    (v.clamp(0.0, 1.0) * max + noise(x + c * 23, y + c * 41)).round().clamp(0.0, max)
}
/// The same for the components of a row of a picture, whose noise is looked up once.
pub struct Row([&'static [f32; SIDE]; 3]);
impl Row {
    pub fn of(y: usize) -> Row {
        static TILE: std::sync::LazyLock<Box<[[f32; SIDE]; SIDE]>> = std::sync::LazyLock::new(|| {
            let mut t = Box::new([[0.0; SIDE]; SIDE]);
            t.iter_mut().enumerate().for_each(|(y, r)| r.iter_mut().enumerate().for_each(|(x, v)| *v = noise(x, y)));
            t
        });
        Row([0, 1, 2].map(|c| &TILE[(y + c * 41) % SIDE]))
    }
    #[inline]
    pub fn quantize(&self, v: f32, max: f32, x: usize, c: usize) -> f32 {
        (v.clamp(0.0, 1.0) * max + self.0[c][(x + c * 23) % SIDE]).round().clamp(0.0, max)
    }
}
/// The tile as a Metal constant.
pub fn msl() -> String {
    let mut s = format!("constant ushort BLUE[{}] = {{", SIDE * SIDE);
    for i in 0..SIDE * SIDE {
        s += &rank(i % SIDE, i / SIDE).to_string();
        s.push(',')
    }
    s + "};\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounding_keeps_means_and_codes() {
        let mut seen = vec![false; SIDE * SIDE];
        (0..SIDE * SIDE).for_each(|i| seen[rank(i % SIDE, i / SIDE) as usize] = true);
        assert!(seen.iter().all(|s| *s));
        for k in 0..64 {
            let v = (100.0 + k as f32 / 64.0) / 255.0;
            let m: f64 = (0..SIDE * SIDE).map(|i| quantize(v, 255.0, i % SIDE, i / SIDE, 1) as f64).sum::<f64>() / 4096.0;
            assert!((m - v as f64 * 255.0).abs() < 2e-3, "{k}: {m}");
            // every small area is right, too: no structure that could be seen
            for b in 0..16 {
                let (ox, oy) = (b % 4 * 16, b / 4 * 16);
                let m: f32 = (0..256).map(|i| quantize(v, 255.0, ox + i % 16, oy + i / 16, 0)).sum::<f32>() / 256.0;
                assert!((m - v * 255.0).abs() < 0.04, "{k} {b}: {m}");
            }
        }
        for y in 0..SIDE * 3 {
            let r = Row::of(y);
            for x in 0..SIDE * 2 {
                let v = (x * 7 + y) as f32 / 300.0 - 0.1;
                (0..3).for_each(|c| assert_eq!(r.quantize(v, 255.0, x, c), quantize(v, 255.0, x, y, c)));
            }
        }
        for code in [0.0, 1.0, 127.0, 254.0, 255.0] {
            assert!((0..SIDE * SIDE).all(|i| quantize(code / 255.0, 255.0, i % SIDE, i / SIDE, 2) == code));
        }
    }
}
