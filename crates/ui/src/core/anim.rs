//! Animation curves: closed-form springs and eases, independent of the frame rate.

/// How a value moves towards its target.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Motion {
    /// Physical spring. `response` = seconds of one undamped period, `damping` 1 = no overshoot.
    Spring {
        response: f32,
        damping: f32,
    },
    /// Ease-out over a fixed time.
    Ease(f32),
    Linear(f32),
    /// CSS cubic-bezier over a fixed time.
    Curve(f32, [f32; 4]),
    /// Exponential approach; `half` = seconds until half the distance is left.
    Decay(f32),
    Instant,
}
impl Motion {
    pub const SMOOTH: Motion = Motion::Spring { response: 0.28, damping: 1.0 };
    pub const SNAPPY: Motion = Motion::Spring { response: 0.32, damping: 0.82 };
}
/// Animated scalar.
#[derive(Copy, Clone, Debug)]
pub struct Anim {
    pub v: f32,
    pub vel: f32,
    from: f32,
    target: f32,
    t: f32,
}
impl Anim {
    pub fn at(v: f32) -> Anim {
        Anim { v, vel: 0.0, from: v, target: v, t: 0.0 }
    }
    /// Advance by dt; returns true while moving.
    pub fn step(&mut self, target: f32, m: Motion, dt: f32) -> bool {
        if target != self.target {
            self.from = self.v;
            self.target = target;
            self.t = 0.0;
        }
        if self.v == target && self.vel == 0.0 {
            return false;
        }
        let dt = dt.clamp(0.0, 0.1);
        match m {
            Motion::Instant => {
                self.v = target;
                self.vel = 0.0;
            }
            Motion::Ease(d) | Motion::Linear(d) | Motion::Curve(d, _) => {
                self.t += dt;
                let x = (self.t / d.max(1e-4)).min(1.0);
                let y = match m {
                    Motion::Linear(_) => x,
                    Motion::Curve(_, c) => cubic_bezier(c, x),
                    _ => ease_out(x),
                };
                self.v = self.from + (target - self.from) * y;
                self.vel = 0.0;
                if x >= 1.0 {
                    self.v = target;
                }
            }
            Motion::Decay(h) => {
                self.v = target + (self.v - target) * 0.5f32.powf(dt / h.max(1e-4));
                self.vel = 0.0;
            }
            Motion::Spring { response, damping } => {
                let w = std::f32::consts::TAU / response.max(1e-3);
                let d = self.v - target;
                if damping >= 0.999 {
                    let k = self.vel + w * d;
                    let e = (-w * dt).exp();
                    self.v = target + (d + k * dt) * e;
                    self.vel = (self.vel - w * k * dt) * e;
                } else {
                    let z = damping.max(0.05);
                    let wd = w * (1.0 - z * z).sqrt();
                    let b = (self.vel + z * w * d) / wd;
                    let e = (-z * w * dt).exp();
                    let (s, c) = (wd * dt).sin_cos();
                    self.v = target + e * (d * c + b * s);
                    self.vel = e * ((b * wd - z * w * d) * c - (d * wd + z * w * b) * s);
                }
            }
        }
        let eps = 1e-3 * (1.0 + target.abs() * 0.01);
        if (self.v - target).abs() < eps && self.vel.abs() < eps * 10.0 {
            self.v = target;
            self.vel = 0.0;
            return false;
        }
        true
    }
}
/// y(x) of the CSS timing curve (0,0) (x1,y1) (x2,y2) (1,1).
pub fn cubic_bezier(c: [f32; 4], x: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let f = |a: f32, b: f32, t: f32| ((1.0 - 3.0 * b + 3.0 * a) * t + (3.0 * b - 6.0 * a)) * t * t + 3.0 * a * t;
    let (mut lo, mut hi) = (0.0, 1.0);
    let mut t = x;
    for _ in 0..24 {
        let v = f(c[0], c[2], t);
        if (v - x).abs() < 1e-5 {
            break;
        }
        if v < x {
            lo = t
        } else {
            hi = t
        }
        t = (lo + hi) * 0.5;
    }
    f(c[1], c[3], t)
}
pub fn ease_out(x: f32) -> f32 {
    let u = 1.0 - x;
    1.0 - u * u * u
}
pub fn ease_in_out(x: f32) -> f32 {
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converges_at_any_rate() {
        for m in [
            Motion::SMOOTH,
            Motion::SNAPPY,
            Motion::Ease(0.12),
            Motion::Linear(0.1),
            Motion::Curve(0.16, [0.16, 1.0, 0.3, 1.0]),
            Motion::Decay(0.05),
        ] {
            let mut ends = vec![];
            for hz in [30.0, 60.0, 120.0] {
                let mut a = Anim::at(0.0);
                let mut t = 0.0;
                while a.step(1.0, m, 1.0 / hz) {
                    t += 1.0 / hz;
                    assert!(t < 3.0 && a.v.is_finite() && a.v < 1.3, "{m:?}");
                }
                assert_eq!(a.v, 1.0);
                ends.push(t);
            }
            assert!((ends[0] - ends[2]).abs() < 0.12, "{m:?} {ends:?}");
        }
    }
    #[test]
    fn spring_is_step_size_independent() {
        let (mut a, mut b) = (Anim::at(0.0), Anim::at(0.0));
        a.step(1.0, Motion::SNAPPY, 0.1);
        for _ in 0..10 {
            b.step(1.0, Motion::SNAPPY, 0.01);
        }
        assert!((a.v - b.v).abs() < 1e-4);
    }
}
