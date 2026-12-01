//! Seeded choice: the same seed gives the same film.

/// SplitMix64.
#[derive(Clone, Debug)]
pub struct Seed(u64);
impl Seed {
    pub fn new(s: u64) -> Seed {
        Seed(s ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}
/// 0..1 for a thing that has a name: it does not depend on what was asked before.
pub fn noise(seed: u64, a: u64, b: u64) -> f32 {
    let mut s = Seed::new(seed ^ a.wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ b.wrapping_mul(0xA24B_AED4_963E_E407));
    s.next();
    (s.next() >> 40) as f32 / (1u64 << 24) as f32
}
