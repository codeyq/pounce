//! Curves as chords: as many as keep the drawing within 0.15 device pixels of the curve, at every size and scale.
use super::*;

/// Largest distance between a drawn chord and its curve (device pixels).
pub const CHORD: f32 = 0.15;

/// Number of chords for an arc of `r` device pixels (section 3, rule 7 of the specification).
pub fn arc_steps(r: f32, span: f32) -> usize {
    use std::f32::consts::TAU;
    let full = (TAU * (r.max(0.0) / (2.0 * CHORD)).sqrt()).ceil().clamp(72.0, 720.0);
    ((span.abs() / TAU * full).ceil() as usize).max(2)
}
/// Number of chords for a cubic whose points are `scale` device pixels per unit.
pub fn bezier_steps(p: [Vec2; 4], scale: f32) -> usize {
    let d = (p[0] - p[1] * 2.0 + p[2]).len().max((p[1] - p[2] * 2.0 + p[3]).len()) * scale;
    // the distance is at most |B''| / 8n², and B'' is at most 6 d
    ((d * 0.75 / CHORD).sqrt().ceil() as usize).clamp(2, 720)
}
pub fn bezier_at(p: [Vec2; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
}
impl Painter {
    /// Closed outline of an ellipse with radii `r`, turned by `angle` (radians). Points of the interface.
    pub fn ellipse_points(&self, c: Vec2, r: Vec2, angle: f32) -> Vec<Vec2> {
        let n = arc_steps(r.x.abs().max(r.y.abs()) * self.scale, std::f32::consts::TAU);
        let (sa, ca) = angle.sin_cos();
        (0..n)
            .map(|i| {
                let (s, k) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
                let (x, y) = (r.x * k, r.y * s);
                vec2(c.x + x * ca - y * sa, c.y + x * sa + y * ca)
            })
            .collect()
    }
    /// Points of a cubic, both ends included.
    pub fn bezier_points(&self, p: [Vec2; 4]) -> Vec<Vec2> {
        let n = bezier_steps(p, self.scale);
        (0..=n).map(|i| bezier_at(p, i as f32 / n as f32)).collect()
    }
    /// Points of a function of x, both ends included: dense where it bends, never further apart than 8 points. `f` gives y in points.
    pub fn curve_points(&self, x0: f32, x1: f32, mut f: impl FnMut(f32) -> f32) -> Vec<Vec2> {
        let mut o = vec![vec2(x0, f(x0))];
        let n = ((x1 - x0).abs() / 8.0).ceil().max(1.0) as usize;
        for i in 1..=n {
            let x = x0 + (x1 - x0) * i as f32 / n as f32;
            let (a, b) = (o[o.len() - 1], vec2(x, f(x)));
            self.bend(a, b, &mut f, &mut o, 6);
        }
        o
    }
    fn bend(&self, a: Vec2, b: Vec2, f: &mut dyn FnMut(f32) -> f32, o: &mut Vec<Vec2>, depth: u32) {
        let e = b - a;
        // a quarter catches bends that are symmetrical around the middle
        let far = |x: f32, f: &mut dyn FnMut(f32) -> f32| {
            let y = f(x);
            ((y - a.y) * e.x - (x - a.x) * e.y).abs() / e.len().max(1e-6) * self.scale
        };
        if depth > 0 && e.x.abs() * self.scale > 0.5 {
            let d = far(a.x + e.x * 0.5, f).max(far(a.x + e.x * 0.25, f)).max(far(a.x + e.x * 0.75, f));
            if d > CHORD {
                let x = a.x + e.x * 0.5;
                let m = vec2(x, f(x));
                self.bend(a, m, f, o, depth - 1);
                return self.bend(m, b, f, o, depth - 1);
            }
        }
        o.push(b);
    }
    /// Outline of an ellipse.
    pub fn ellipse(&mut self, c: Vec2, r: Vec2, angle: f32, w: f32, color: Color) {
        let p = self.ellipse_points(c, r, angle);
        self.polyline(&p, w, color, true);
    }
    /// Cubic Bézier stroke.
    pub fn bezier(&mut self, p: [Vec2; 4], w: f32, c0: Color, c1: Color) {
        let pts = self.bezier_points(p);
        let n = (pts.len() - 1) as f32;
        self.polyline_ex(&pts, w, &|i| c0.mix(c1, i as f32 / n), false, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Largest distance of the curve from its chords, in device pixels.
    fn error(chords: &[Vec2], closed: bool, curve: &[Vec2], scale: f32) -> f32 {
        let n = chords.len();
        curve
            .iter()
            .map(|p| {
                (0..if closed { n } else { n - 1 })
                    .map(|i| {
                        let (a, b) = (chords[i], chords[(i + 1) % n]);
                        let e = b - a;
                        let t = (((p.x - a.x) * e.x + (p.y - a.y) * e.y) / (e.x * e.x + e.y * e.y).max(1e-9)).clamp(0.0, 1.0);
                        p.dist(a + e * t)
                    })
                    .fold(f32::MAX, f32::min)
            })
            .fold(0.0, f32::max)
            * scale
    }
    #[test]
    fn chords_stay_within_the_error() {
        for scale in [1.0, 2.0] {
            let mut p = Painter::new();
            p.scale = scale;
            for r in [vec2(4.0, 4.0), vec2(60.0, 20.0), vec2(400.0, 220.0), vec2(1600.0, 900.0)] {
                let c = vec2(300.0, 200.0);
                let e = p.ellipse_points(c, r, 0.7);
                let fine: Vec<Vec2> = (0..4096)
                    .map(|i| {
                        let (s, k) = (i as f32 / 4096.0 * std::f32::consts::TAU).sin_cos();
                        let (sa, ca) = 0.7f32.sin_cos();
                        vec2(c.x + r.x * k * ca - r.y * s * sa, c.y + r.x * k * sa + r.y * s * ca)
                    })
                    .collect();
                let err = error(&e, true, &fine, scale);
                assert!(err <= CHORD * 1.05, "{r:?} at {scale}: {err} with {}", e.len());
                assert!(e.len() <= 720);
            }
            let b = [vec2(0.0, 0.0), vec2(900.0, 0.0), vec2(100.0, 700.0), vec2(1000.0, 700.0)];
            let fine: Vec<Vec2> = (0..=4096).map(|i| bezier_at(b, i as f32 / 4096.0)).collect();
            assert!(error(&p.bezier_points(b), false, &fine, scale) <= CHORD * 1.05);
            let f = |x: f32| 200.0 + 150.0 * (x * 0.03).sin() + 40.0 * (x * 0.2).cos();
            let pts = p.curve_points(0.0, 800.0, f);
            let fine: Vec<Vec2> = (0..=8000).map(|i| vec2(i as f32 * 0.1, f(i as f32 * 0.1))).collect();
            assert!(error(&pts, false, &fine, scale) <= CHORD * 1.5, "{}", error(&pts, false, &fine, scale));
            let line = p.curve_points(0.0, 800.0, |x| 3.0 * x);
            assert!(line.len() <= 101, "a straight line needs no extra points: {}", line.len());
        }
        assert!(arc_steps(1.0, std::f32::consts::TAU) >= 6 && arc_steps(0.0, 1.0) >= 2);
    }
}
