//! A display with a known error and the probe before it: what the calibration is tried with, where there is neither.
use super::{Light, Probe, matrix};
use crate::matrix::{D65, Xy};
use pn_base::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Simulated {
    pub primaries: [Xy; 3],
    pub white: Xy,
    /// Light of white and the light that is there where it should be dark, in cd/m².
    pub peak: f64,
    pub black: Light,
    /// The curve of each channel.
    pub gamma: [f64; 3],
    /// How much of each channel the two others add to it (0: none).
    pub mixed: f64,
    /// An S in the curve of all (0: none).
    pub bent: f64,
    /// What the probe is off by at random, as a share of the light (0.002: two thousandths).
    pub noise: f64,
    pub seed: u64,
}
impl Default for Simulated {
    /// As it should be for Rec.709 with a gamma of 2.4.
    fn default() -> Self {
        Simulated { primaries: [(0.640, 0.330), (0.300, 0.600), (0.150, 0.060)], white: D65, peak: 100.0, black: [0.0; 3], gamma: [2.4; 3], mixed: 0.0, bent: 0.0, noise: 0.0, seed: 1 }
    }
}
impl Simulated {
    /// The light of codes, without what the probe adds.
    pub fn light(&self, code: [f64; 3]) -> Light {
        let one: [f64; 3] = std::array::from_fn(|i| {
            let v = code[i].clamp(0.0, 1.0);
            let v = v + self.bent * (v - 0.5) * v * (1.0 - v) * 4.0;
            v.max(0.0).powf(self.gamma[i])
        });
        let l: [f64; 3] = std::array::from_fn(|i| one[i] * (1.0 - self.mixed) + self.mixed * one[(i + 1) % 3] * one[(i + 2) % 3]);
        let x = matrix(self.primaries, self.white).apply(l);
        std::array::from_fn(|i| self.black[i] + (self.peak) * x[i])
    }
    /// From -1 to 1, one after the other (SplitMix64, Steele, Lea and Flood 2014; public domain).
    fn chance(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}
impl Probe for Simulated {
    fn name(&self) -> String {
        "Simulated".into()
    }
    fn read(&mut self, sent: [f64; 3]) -> Result<Light> {
        let l = self.light(sent);
        let n = self.noise;
        Ok(l.map(|x| x * (1.0 + n * self.chance())))
    }
}
