//! Materials in f64: what the kernel computes in floats, and the tables it reads.
//!
//! Trowbridge-Reitz (GGX) with the height-correlated shadowing of Smith and Fresnel's reflectance after Schlick (B. Walter et al., Microfacet Models for Refraction
//! through Rough Surfaces, EGSR 2007; E. Heitz, Understanding the Masking-Shadowing Function in Microfacet-Based BRDFs, JCGT 3(2), 2014). Light that is scattered
//! more than once between facets is put back by the share of one scattering (E. Turquin, Practical multiple scattering compensation for microfacet models, 2019).
//! The diffuse part takes what the specular one leaves, for both directions (C. Kelemen, L. Szirmay-Kalos, EG 2001). Phong's lobe as E. Lafortune and Y. Willems
//! (Using the modified Phong reflectance model, 1994) normalise it, Blinn's as the closed form of its greatest albedo.
use crate::math::{V, add, dot, mul, sub, unit};
use std::f64::consts::PI;
use std::sync::OnceLock;

/// Places of the table along the cosine and along the roughness.
pub const SIDE: usize = 32;
/// The least roughness squared: a mirror is what is smoother.
pub const LEAST: f64 = 1e-3;

pub fn alpha(rough: f64) -> f64 {
    (rough * rough).clamp(LEAST, 1.0)
}
pub fn d(nh: f64, a: f64) -> f64 {
    let k = nh * nh * (a * a - 1.0) + 1.0;
    a * a / (PI * k * k)
}
/// Shadowing over four cosines.
pub fn vis(nl: f64, nv: f64, a: f64) -> f64 {
    let a = a * a;
    0.5 / (nl * (nv * nv * (1.0 - a) + a).sqrt() + nv * (nl * nl * (1.0 - a) + a).sqrt()).max(1e-12)
}
pub fn fresnel(f0: f64, vh: f64) -> f64 {
    f0 + (1.0 - f0) * (1.0 - vh).clamp(0.0, 1.0).powi(5)
}
/// Light that one scattering of the facets reflects of a uniform surrounding, as `f0 * .0 + .1`.
pub fn reflected(mu: f64, rough: f64, steps: usize) -> (f64, f64) {
    let a = alpha(rough);
    let mu = mu.clamp(1e-3, 1.0);
    let v = [(1.0 - mu * mu).sqrt(), 0.0, mu];
    let (mut x, mut y) = (0.0, 0.0);
    for i in 0..steps {
        for j in 0..steps {
            let (u, w) = ((i as f64 + 0.5) / steps as f64, (j as f64 + 0.5) / steps as f64);
            // normals of facets by how many there are
            let c = ((1.0 - u) / (1.0 + (a * a - 1.0) * u)).sqrt();
            let s = (1.0 - c * c).max(0.0).sqrt();
            let h = [s * (2.0 * PI * w).cos(), s * (2.0 * PI * w).sin(), c];
            let vh = dot(v, h);
            let l = sub(mul(h, 2.0 * vh), v);
            if l[2] <= 0.0 || vh <= 0.0 {
                continue;
            }
            let g = vis(l[2], mu, a) * 4.0 * l[2] * vh / c.max(1e-12);
            let f = (1.0 - vh).powi(5);
            x += g * (1.0 - f);
            y += g * f
        }
    }
    let n = (steps * steps) as f64;
    (x / n, y / n)
}
/// Rows of roughness (0 to 1) of cosines (0 to 1): what `reflected` says; behind them per roughness the means of what is reflected, by powers of `f0`.
pub fn table() -> &'static (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    static T: OnceLock<(Vec<[f32; 4]>, Vec<[f32; 4]>)> = OnceLock::new();
    T.get_or_init(|| {
        let at = |i: usize| i as f64 / (SIDE - 1) as f64;
        let mut all = vec![];
        let mut means = vec![];
        for r in 0..SIDE {
            let row: Vec<(f64, f64)> = (0..SIDE).map(|m| reflected(at(m), at(r), 48)).collect();
            // twice the integral of the cosine times it, by trapezia of the table as it is read
            let mut q = [0.0; 3];
            for m in 0..SIDE - 1 {
                const N: usize = 8;
                for s in 0..N {
                    let t = (s as f64 + 0.5) / N as f64;
                    let mu = (m as f64 + t) / (SIDE - 1) as f64;
                    let (a, b) = (row[m].0 * (1.0 - t) + row[m + 1].0 * t, row[m].1 * (1.0 - t) + row[m + 1].1 * t);
                    let k = (1.0 - a - b) / (a + b).max(1e-6);
                    let w = 2.0 * mu / (N * (SIDE - 1)) as f64;
                    q[0] += b * w;
                    q[1] += (a + b * k) * w;
                    q[2] += a * k * w
                }
            }
            all.extend(row.iter().map(|x| [x.0 as f32, x.1 as f32, 0.0, 0.0]));
            means.push([q[0] as f32, q[1] as f32, q[2] as f32, 0.0])
        }
        (all, means)
    })
}
/// The same out of the table.
pub fn read(mu: f64, rough: f64) -> (f64, f64) {
    let t = &table().0;
    let (x, y) = (mu.clamp(0.0, 1.0) * (SIDE - 1) as f64, rough.clamp(0.0, 1.0) * (SIDE - 1) as f64);
    let (i, j) = ((x as usize).min(SIDE - 2), (y as usize).min(SIDE - 2));
    let (fx, fy) = (x - i as f64, y - j as f64);
    let v = |i: usize, j: usize, k: usize| t[j * SIDE + i][k] as f64;
    let m = |k: usize| (v(i, j, k) * (1.0 - fx) + v(i + 1, j, k) * fx) * (1.0 - fy) + (v(i, j + 1, k) * (1.0 - fx) + v(i + 1, j + 1, k) * fx) * fy;
    (m(0), m(1))
}
fn mean(f0: f64, rough: f64) -> f64 {
    let t = &table().1;
    let y = rough.clamp(0.0, 1.0) * (SIDE - 1) as f64;
    let j = (y as usize).min(SIDE - 2);
    let q: [f64; 3] = std::array::from_fn(|k| t[j][k] as f64 * (1.0 - (y - j as f64)) + t[j + 1][k] as f64 * (y - j as f64));
    q[0] + f0 * q[1] + f0 * f0 * q[2]
}
/// What is reflected of a uniform surrounding by the specular part, with what is scattered more than once.
pub fn albedo(f0: f64, mu: f64, rough: f64) -> f64 {
    let (a, b) = read(mu, rough);
    (f0 * a + b) * (1.0 + f0 * (1.0 - a - b) / (a + b).max(1e-6))
}
/// One channel of the physically based material: reflected light for light of irradiance 1 from `l`, seen from `v` (both away from the surface; the normal is n).
#[derive(Copy, Clone, Debug)]
pub struct Pbr {
    pub color: f64,
    pub metal: f64,
    pub rough: f64,
    pub f0: f64,
}
impl Pbr {
    pub fn f(&self, n: V, l: V, v: V) -> f64 {
        let (nl, nv) = (dot(n, l), dot(n, v));
        if nl <= 0.0 || nv <= 0.0 {
            return 0.0;
        }
        let h = unit(add(l, v));
        let a = alpha(self.rough);
        let f0 = self.f0 * (1.0 - self.metal) + self.color * self.metal;
        let (x, y) = read(nv, self.rough);
        let spec = d(dot(n, h).clamp(0.0, 1.0), a) * vis(nl, nv, a) * fresnel(f0, dot(v, h)) * (1.0 + f0 * (1.0 - x - y) / (x + y).max(1e-6));
        let left = (1.0 - albedo(self.f0, nl, self.rough)) * (1.0 - albedo(self.f0, nv, self.rough)) / (1.0 - mean(self.f0, self.rough)).max(1e-6);
        spec + self.color * (1.0 - self.metal) * left / PI
    }
}
/// Phong's lobe: `n` is the exponent, `r` the cosine between the mirrored light and the eye.
pub fn phong(r: f64, n: f64) -> f64 {
    (n + 2.0) / (2.0 * PI) * r.max(0.0).powf(n)
}
/// Blinn's, of the cosine between the normal and the half vector.
pub fn blinn(nh: f64, n: f64) -> f64 {
    (n + 2.0) * (n + 4.0) / (8.0 * PI * ((2.0f64).powf(-n * 0.5) + n)) * nh.max(0.0).powf(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What a function reflects of a uniform surrounding, summed over the half sphere.
    fn all(f: impl Fn(V) -> f64) -> f64 {
        let n = 400;
        let mut s = 0.0;
        for i in 0..n {
            for j in 0..n {
                // cosine weighted: the mean of f times pi
                let (u, w) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                let (r, p) = (u.sqrt(), 2.0 * PI * w);
                s += f([r * p.cos(), r * p.sin(), (1.0 - u).sqrt()])
            }
        }
        s * PI / (n * n) as f64
    }
    #[test]
    fn nothing_reflects_more_than_there_is() {
        let z = [0.0, 0.0, 1.0];
        for rough in [0.3, 0.5, 0.8, 1.0] {
            for mu in [0.2f64, 0.5, 0.9, 1.0] {
                let v = [(1.0 - mu * mu).sqrt(), 0.0, mu];
                for (color, metal) in [(1.0, 0.0), (1.0, 1.0), (0.5, 0.5), (0.2, 0.0)] {
                    let m = Pbr { color, metal, rough, f0: 0.04 };
                    let e = all(|l| m.f(z, l, v));
                    assert!(e <= 1.012, "{rough} {mu} {color} {metal}: {e}");
                    if color == 1.0 {
                        // (white: all of it comes back)
                        assert!(e > 0.975, "{rough} {mu} {metal}: {e}")
                    }
                }
            }
        }
    }
    #[test]
    fn it_is_the_same_both_ways_round() {
        // the diffuse part is reciprocal: of a rough dielectric the specular one nearly
        let m = Pbr { color: 0.6, metal: 0.0, rough: 1.0, f0: 0.0 };
        let (l, v) = (unit([0.3, 0.2, 0.9]), unit([-0.6, 0.1, 0.4]));
        let z = [0.0, 0.0, 1.0];
        assert!((m.f(z, l, v) - m.f(z, v, l)).abs() < 2e-3)
    }
    #[test]
    fn lobes_have_their_closed_forms() {
        // the integral of D times the cosine is one
        for a in [0.05, 0.3, 1.0] {
            let n = 4000;
            let s: f64 = (0..n).map(|i| (i as f64 + 0.5) / n as f64).map(|u| d(u, a) * u).sum::<f64>() * 2.0 * PI / n as f64;
            assert!((s - 1.0).abs() < 2e-2, "{a}: {s}")
        }
        // Phong at normal incidence: all of it; Blinn: all of it at its greatest
        for e in [1.0, 10.0, 100.0] {
            let z = [0.0, 0.0, 1.0];
            assert!((all(|l| phong(l[2], e)) - 1.0).abs() < 1e-2);
            let b = all(|l| blinn(unit(add(l, z))[2], e));
            assert!((b - 1.0).abs() < 1e-2, "{e}: {b}")
        }
        // GGX of alpha 1 seen and lit from straight above: 1 / (4 pi)
        let m = Pbr { color: 0.0, metal: 0.0, rough: 1.0, f0: 1.0 };
        let (x, y) = read(1.0, 1.0);
        let k = 1.0 + (1.0 - x - y) / (x + y);
        assert!((m.f([0., 0., 1.], [0., 0., 1.], [0., 0., 1.]) / k - 1.0 / (4.0 * PI)).abs() < 1e-9)
    }
}
