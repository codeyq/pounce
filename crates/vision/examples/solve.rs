//! Time to solve a virtual camera: `cargo run --release -p pn-vision --example solve -- [frames …]`
use pn_base::FrameRate;
use pn_vision::camera::{CameraPath, Model, Motion};
use pn_vision::geom::{Mat3, Pose};
use pn_vision::stabilize::{Method, Settings, Stabilization};
use std::time::Instant;

/// Normally distributed numbers.
struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * self.unit().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
}
fn main() -> pn_base::Result<()> {
    let given: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    for n in if given.is_empty() { vec![250, 750, 3000, 9000] } else { given } {
        let mut r = Rng(88172645463325252 + 7);
        // a hand that wanders and trembles
        let mut v = [0.0f64; 4];
        let motion: Vec<Motion> = (0..n)
            .map(|i| {
                v = std::array::from_fn(|k| v[k] * 0.92 + r.normal() * [0.0016, 0.0016, 0.0004, 0.0008][k]);
                let p = Pose { pos: [v[0] + r.normal() * 0.001, v[1]], scale: 1.0 + v[2] * 0.3, rotation: v[3], ..Default::default() };
                Motion { m: if i == 0 { Mat3::ID } else { p.matrix([0.0; 2]) }, confidence: 1.0, cut: false, sigma: 0.0, depth: None }
            })
            .collect();
        let path = CameraPath { first: 0, aspect: 16.0 / 9.0, model: Model::Similarity, readout: 0.3, motion };
        for (name, s) in [
            ("cinematic", Settings::default()),
            ("lock", Settings { lock: true, ..Default::default() }),
            ("smooth 1 s", Settings { method: Method::Gaussian { seconds: 1.0 }, ..Default::default() }),
        ] {
            let t = Instant::now();
            let x = Stabilization::new(1, 0, FrameRate::new(25, 1), path.clone(), s)?;
            let solved = t.elapsed();
            let t = Instant::now();
            let z = x.auto_zoom(0, 1.0);
            let (a, b) = x.shake();
            println!(
                "{n:>6} frames  {name:<11} {:>8.1} ms, zoom table {:>6.2} ms   zoom {z:.3}, shake {a:.2} -> {b:.3} px",
                solved.as_secs_f64() * 1e3,
                t.elapsed().as_secs_f64() * 1e3
            );
        }
    }
    Ok(())
}
