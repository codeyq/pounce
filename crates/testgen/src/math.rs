//! Small vector math, deterministic noise and easing used by scene set-up and camera paths.
pub type V3 = [f32; 3];
pub fn v3(x: f32, y: f32, z: f32) -> V3 { [x, y, z] }
pub fn add(a: V3, b: V3) -> V3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
pub fn sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
pub fn mul(a: V3, s: f32) -> V3 { [a[0] * s, a[1] * s, a[2] * s] }
pub fn mix3(a: V3, b: V3, t: f32) -> V3 { [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)] }
pub fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn cross(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
pub fn len(a: V3) -> f32 { dot(a, a).sqrt() }
pub fn norm(a: V3) -> V3 { mul(a, 1.0 / len(a).max(1e-20)) }
pub use pn_base::lerp;
pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// Quintic ease in/out.
pub fn ease(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * t * (t * (t * 6.0 - 15.0) + 10.0) }
/// Constant-speed move with gentle start and stop (`k` = fraction of the duration spent on each ramp).
pub fn glide(t: f32, k: f32) -> f32 {
    let (t, k) = (t.clamp(0.0, 1.0), k.clamp(1e-3, 0.5));
    let v = 1.0 / (1.0 - k);
    // velocity ramps with a raised cosine; integrate analytically
    let ramp = |x: f32| 0.5 * (x - k / std::f32::consts::PI * (std::f32::consts::PI * x / k).sin());
    if t < k { v * ramp(t) } else if t > 1.0 - k { 1.0 - v * ramp(1.0 - t) } else { v * (k * 0.5 + (t - k)) }
}
pub fn rot_axis(v: V3, k: V3, a: f32) -> V3 { let (s, c) = a.sin_cos(); add(add(mul(v, c), mul(cross(k, v), s)), mul(k, dot(k, v) * (1.0 - c))) }
/// Unit vector from azimuth (0 = +z, clockwise towards +x) and elevation in degrees.
pub fn dir_deg(az: f32, el: f32) -> V3 { let (a, e) = (az.to_radians(), el.to_radians()); [a.sin() * e.cos(), e.sin(), a.cos() * e.cos()] }

#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng { Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) ^ 0xD1B54A32D192ED03) }
    pub fn u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    /// 0..1
    pub fn f(&mut self) -> f32 { (self.u64() >> 40) as f32 / (1u64 << 24) as f32 }
    pub fn range(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.f() }
    pub fn below(&mut self, n: u32) -> u32 { (self.u64() % n.max(1) as u64) as u32 }
    pub fn gauss(&mut self) -> f32 { (-2.0 * (1.0 - self.f()).max(1e-12).ln()).sqrt() * (std::f32::consts::TAU * self.f()).cos() }
}
pub fn hash_i(x: i32, y: i32, s: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ s.wrapping_mul(0xcb1ab31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846ca68b);
    h ^ (h >> 16)
}
pub fn hash_f(x: i32, y: i32, s: u32) -> f32 { (hash_i(x, y, s) >> 8) as f32 / 16_777_216.0 }
/// 2D gradient noise, about -1..1.
pub fn noise2(x: f32, y: f32, s: u32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let u = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let g = |i: i32, j: i32| { let a = hash_f(ix + i, iy + j, s) * std::f32::consts::TAU; a.cos() * (fx - i as f32) + a.sin() * (fy - j as f32) };
    lerp(lerp(g(0, 0), g(1, 0), u(fx)), lerp(g(0, 1), g(1, 1), u(fx)), u(fy)) * 1.41
}
pub fn fbm2(x: f32, y: f32, oct: u32, s: u32) -> f32 {
    let (mut a, mut sum, mut px, mut py) = (0.5, 0.0, x, y);
    for i in 0..oct {
        sum += a * noise2(px, py, s.wrapping_add(i * 131));
        (px, py) = ((px * 0.8 - py * 0.6) * 2.02 + 17.3, (px * 0.6 + py * 0.8) * 2.02 + 9.1);
        a *= 0.5;
    }
    sum
}
pub fn ridged2(x: f32, y: f32, oct: u32, s: u32) -> f32 {
    let (mut a, mut sum, mut w, mut px, mut py) = (0.5, 0.0, 1.0f32, x, y);
    for i in 0..oct {
        let n = 1.0 - noise2(px, py, s.wrapping_add(i * 177)).abs();
        let n = n * n * w;
        w = (n * 1.8).clamp(0.0, 1.0);
        sum += a * n;
        (px, py) = ((px * 0.8 - py * 0.6) * 2.03 + 5.7, (px * 0.6 + py * 0.8) * 2.03 + 31.1);
        a *= 0.5;
    }
    sum
}
/// Smooth 1D noise with continuous second derivative (camera shake), about -1..1.
pub fn wobble(t: f32, s: u32) -> f32 {
    let i = t.floor() as i32;
    let f = t - i as f32;
    let p = |k: i32| hash_f(i + k, 7, s) * 2.0 - 1.0;
    // cubic B-spline (C2)
    let (a, b, c, d) = (p(-1), p(0), p(1), p(2));
    let g = 1.0 - f;
    (a * g * g * g + b * (3.0 * f * f * f - 6.0 * f * f + 4.0) + c * (3.0 * g * g * g - 6.0 * g * g + 4.0) + d * f * f * f) / 6.0 * 1.6
}
pub fn wobble_fbm(t: f32, s: u32) -> f32 { wobble(t, s) * 0.65 + wobble(t * 2.3 + 11.0, s ^ 0x55) * 0.25 + wobble(t * 5.1 + 3.0, s ^ 0xAA) * 0.10 }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glide_ends() {
        for k in [0.1, 0.3, 0.5] {
            assert!(glide(0.0, k).abs() < 1e-5 && (glide(1.0, k) - 1.0).abs() < 1e-5);
            let mut last = -1.0;
            for i in 0..=100 { let v = glide(i as f32 / 100.0, k); assert!(v >= last - 1e-5, "{k} {i} {v} {last}"); last = v }
        }
    }
}
