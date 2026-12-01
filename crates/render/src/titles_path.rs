//! Text along a path: a circle about the place of the title, or outlines through points. Letters stand on it, turned as it goes; lines after the first one
//! lie beside it.
use super::*;

/// Where letters stand, output pixels, with the length up to each point.
pub(super) struct Along {
    pts: Vec<[f32; 2]>,
    len: Vec<f32>,
    /// Runs into its own beginning.
    closed: bool,
    /// Distance at which the text is anchored: its left end, its middle or its right one.
    pub from: f32,
}
/// Points of the parameter: "x,y" corners and "x,y,in x,in y,out x,out y" with handles (relative to the point), shares of the frame. None: it cannot be read.
pub fn points(s: &str) -> Option<Vec<[f32; 6]>> {
    s.split_whitespace()
        .map(|p| {
            let v: Vec<f32> = p.split(',').map(|x| x.trim().parse().ok().filter(|x: &f32| x.is_finite() && x.abs() < 100.0)).collect::<Option<_>>()?;
            match v[..] {
                [x, y] => Some([x, y, 0.0, 0.0, 0.0, 0.0]),
                [x, y, a, b, c, d] => Some([x, y, a, b, c, d]),
                _ => None,
            }
        })
        .collect::<Option<Vec<_>>>()
        .filter(|v| v.len() > 1)
}
impl Along {
    pub fn of(p: &ParamSet, t: Time, w: u32, h: u32, anchor: f32) -> Option<Along> {
        let s = schemas::title();
        let (fw, fh) = (w as f32, h as f32);
        let pos = p.get(s, tt::POSITION, t);
        let (pts, closed) = match p.i(s, tt::PATH, t) {
            1 => {
                let r = p.f(s, tt::PATH_RADIUS, t) * fh;
                if r.abs() < 0.5 {
                    return None;
                }
                let c = [pos[0] * fw, pos[1] * fh];
                // over the top, clockwise; a negative one: along the bottom, the letters towards the middle
                let n = ((r.abs() * 2.0) as usize).clamp(64, 4096);
                let at = |i: usize| {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    let a = if r > 0.0 { a - std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 - a };
                    [c[0] + r.abs() * a.cos(), c[1] + r.abs() * a.sin()]
                };
                ((0..=n).map(at).collect::<Vec<_>>(), true)
            }
            2 => {
                let v = points(&p.text("path_points"))?;
                let px = |x: f32, y: f32| [(x + pos[0] - 0.5) * fw, (y + pos[1] - 0.5) * fh];
                let mut out = vec![px(v[0][0], v[0][1])];
                for k in v.windows(2) {
                    let (a, b) = (k[0], k[1]);
                    let c = [px(a[0], a[1]), px(a[0] + a[4], a[1] + a[5]), px(b[0] + b[2], b[1] + b[3]), px(b[0], b[1])];
                    for i in 1..=64 {
                        let u = i as f32 / 64.0;
                        let k = [(1.0 - u).powi(3), 3.0 * u * (1.0 - u).powi(2), 3.0 * u * u * (1.0 - u), u.powi(3)];
                        out.push([0, 1].map(|n| (0..4).map(|j| k[j] * c[j][n]).sum()))
                    }
                }
                (out, false)
            }
            _ => return None,
        };
        let mut len = vec![0.0f32];
        for k in pts.windows(2) {
            len.push(len[len.len() - 1] + (k[1][0] - k[0][0]).hypot(k[1][1] - k[0][1]))
        }
        let total = *len.last()?;
        if total < 1.0 {
            return None;
        }
        // an open one carries its text from end to end, a circle from its top on
        let from = p.f(s, tt::PATH_OFFSET, t) * 0.01 * total + if closed { 0.0 } else { anchor * total };
        Some(Along { pts, len, closed, from })
    }
    /// Place and direction (radians) at a distance; None: beyond its ends.
    pub fn at(&self, d: f32) -> Option<([f32; 2], f32)> {
        let total = *self.len.last()?;
        let d = if self.closed { d.rem_euclid(total) } else { d };
        if !(0.0..=total).contains(&d) {
            return None;
        }
        let i = self.len.partition_point(|l| *l <= d).clamp(1, self.len.len() - 1);
        let (a, b, l) = (self.pts[i - 1], self.pts[i], (self.len[i] - self.len[i - 1]).max(1e-6));
        let k = (d - self.len[i - 1]) / l;
        // the direction turns evenly between the middles of the pieces: letters do not jump from one to the next
        let dir = |i: usize| (self.pts[i][1] - self.pts[i - 1][1]).atan2(self.pts[i][0] - self.pts[i - 1][0]);
        let (here, n) = (dir(i), self.len.len() - 1);
        let (other, f) = if k < 0.5 { (if i > 1 { Some(i - 1) } else { self.closed.then_some(n) }, 0.5 - k) } else { (if i < n { Some(i + 1) } else { self.closed.then_some(1) }, k - 0.5) };
        let turn = other.map_or(0.0, |o| {
            let d = dir(o) - here;
            d - std::f32::consts::TAU * (d / std::f32::consts::TAU).round()
        });
        // (a corner is a corner)
        let turn = if turn.abs() < 0.3 { turn * f } else { 0.0 };
        Some(([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k], here + turn))
    }
}
