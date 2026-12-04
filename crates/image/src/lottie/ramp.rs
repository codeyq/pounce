//! Gradients, pixel by pixel: the colour of a place is what the format says of the middle of the pixel, linear between its stops, at whatever size it is drawn.
//! (A radial one: SVG 1.1, 13.2.3, as lottie players draw it: from the focus to the circle; a line of no length: the last stop, 13.2.2.)
use super::{Mat, Paint, Stop};

/// What lies at a place: how far along it is, and how much that changes to the next pixel.
enum Along {
    /// `t = x a + y b + c`.
    Line([f64; 3]),
    /// Around a centre, at a distance of one for the last stop.
    Round,
    /// From a focus, at `f` from the centre.
    Focus([f64; 2]),
    /// All of it is the last stop.
    Last,
}
/// As many pixels of a gradient as `w` times `h`, premultiplied, the first of them at `x`, `y` of a picture that its own space goes to by `m`. None: it is none, or
/// nothing is seen of it.
pub fn ramp(paint: &Paint, m: &Mat, [x, y]: [u32; 2], [w, h]: [u32; 2]) -> Option<Vec<u16>> {
    let Paint::Gradient { radial, from, to, focus, stops, alpha } = paint else { return None };
    let back = m.back()?;
    if stops.is_empty() || !back.finite() || *alpha <= 0.0 {
        return None;
    }
    let d = [to[0] - from[0], to[1] - from[1]];
    let long = d[0] * d[0] + d[1] * d[1];
    let b = &back.0;
    // into a space in which the centre is nothing and the radius is one
    let unit = |p: [f64; 2]| [p[0] - from[0], p[1] - from[1]].map(|v| v / long.sqrt());
    let along = match () {
        _ if long < 1e-18 => Along::Last,
        _ if !radial => Along::Line([(b[0] * d[0] + b[1] * d[1]) / long, (b[2] * d[0] + b[3] * d[1]) / long, ((b[4] - from[0]) * d[0] + (b[5] - from[1]) * d[1]) / long]),
        _ if focus == from => Along::Round,
        _ => Along::Focus(unit(*focus)),
    };
    let at = |px: f64, py: f64| -> f64 {
        match &along {
            Along::Line(k) => px * k[0] + py * k[1] + k[2],
            Along::Last => 1.0,
            Along::Round => {
                let p = unit(back.at([px, py]));
                p[0].hypot(p[1])
            }
            Along::Focus(f) => {
                // the circle on the way from the focus (nothing wide) to the last stop that goes through this point
                let p = unit(back.at([px, py]));
                let (u, c) = ([p[0] - f[0], p[1] - f[1]], [-f[0], -f[1]]);
                let (a, bb, cc) = (c[0] * c[0] + c[1] * c[1] - 1.0, u[0] * c[0] + u[1] * c[1], u[0] * u[0] + u[1] * u[1]);
                (bb - (bb * bb - a * cc).max(0.0).sqrt()) / a
            }
        }
    };
    // of a place; which two stops it was between last is where the next pixel looks first
    let of = |t: f64, near: &mut usize| -> [f32; 4] {
        let last = stops.len() - 1;
        let one = |s: &Stop| s.color.map(|v| v as f32);
        // (what is no number stands at the end)
        if t.is_nan() || t >= stops[last].at {
            return one(&stops[last]);
        }
        if t < stops[0].at {
            return one(&stops[0]);
        }
        while stops[*near].at > t {
            *near -= 1
        }
        while stops[*near + 1].at <= t {
            *near += 1
        }
        let (a, b) = (&stops[*near], &stops[*near + 1]);
        let k = ((t - a.at) / (b.at - a.at)) as f32;
        std::array::from_fn(|c| a.color[c] as f32 + (b.color[c] - a.color[c]) as f32 * k)
    };
    // what is shorter than half a pixel is not met by its middle: an edge (two stops in one place) is smooth as any other is
    let short: Vec<(f64, f64)> = stops.windows(2).map(|s| (s[0].at, s[1].at)).collect();
    // how much it changes from one pixel to the next at most: whether any is so short
    let most = match &along {
        Along::Line(k) => k[0].abs() + k[1].abs(),
        Along::Last => 0.0,
        Along::Round => b[..4].iter().map(|v| v.abs()).sum::<f64>() / long.sqrt(),
        Along::Focus(_) => f64::INFINITY,
    };
    let any = short.iter().any(|s| s.1 - s.0 < most / 2.0);
    let alpha = *alpha as f32;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    let mut near = 0;
    for row in 0..h {
        let py = (y + row) as f64 + 0.5;
        for col in 0..w {
            let px = (x + col) as f64 + 0.5;
            let t = at(px, py);
            let wide = match &along {
                _ if !any => 0.0,
                Along::Line(_) | Along::Last => most,
                _ => (at(px + 0.5, py) - at(px - 0.5, py)).abs() + (at(px, py + 0.5) - at(px, py - 0.5)).abs(),
            };
            let many = any && short.iter().any(|s| s.1 - s.0 < wide / 2.0 && s.0 < t + wide / 2.0 && s.1 > t - wide / 2.0);
            let c = if many {
                let mut sum = [0.0f32; 4];
                for j in 0..64 {
                    let c = of(at(px + ((j % 8) as f64 - 3.5) / 8.0, py + ((j / 8) as f64 - 3.5) / 8.0), &mut near);
                    let a = c[3] * alpha;
                    sum = [sum[0] + c[0] * a, sum[1] + c[1] * a, sum[2] + c[2] * a, sum[3] + a]
                }
                sum.map(|v| v / 64.0)
            } else {
                let c = of(t, &mut near);
                let a = c[3] * alpha;
                [c[0] * a, c[1] * a, c[2] * a, a]
            };
            out.extend(c.map(|v| (v * 65535.0 + 0.5) as u16))
        }
    }
    Some(out)
}
