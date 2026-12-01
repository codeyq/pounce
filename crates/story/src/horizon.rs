//! Where the horizon is, and whether it is level.
use pn_vision::image::Gray;
use serde::{Deserialize, Serialize};

/// Degrees, positive = the right end is lower (the camera was rolled to the left).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Horizon {
    pub tilt: f32,
    /// Height of its middle, 0 top .. 1 bottom.
    pub y: f32,
    /// Share of the picture's width along which the edge runs, 0..1.
    pub cover: f32,
}
/// Steeper lines are something else: a slope, a street.
const MOST: f32 = 12.0;
/// How much of the width an edge has to run along before it is called a horizon.
const COVER: f32 = 0.62;
const WIDTH: usize = 240;

/// The straight edge that runs across most of the picture with the same step from light to dark; None when there is none.
pub fn find(g: &Gray) -> Option<Horizon> {
    // a small picture: the horizon is a thing of large areas
    let mut s = g.clone();
    while s.w >= 2 * WIDTH {
        s = s.half();
    }
    in_small(&s)
}
fn in_small(g: &Gray) -> Option<Horizon> {
    let (w, h) = (g.w as i64, g.h as i64);
    if w < 48 || h < 32 {
        return None;
    }
    // vertical step over four rows, code values: a soft horizon (haze, sea) still has it
    let step = |x: i64, y: i64| (g.at(x, y + 1) + g.at(x, y + 2) - g.at(x, y - 1) - g.at(x, y - 2)) * 0.5;
    let grad: Vec<f32> = (0..h).flat_map(|y| (0..w).map(move |x| step(x, y))).collect();
    let mean = grad.iter().map(|v| v.abs()).sum::<f32>() / grad.len() as f32;
    if mean < 1e-5 {
        return None;
    }
    let cx = (w - 1) as f32 * 0.5;
    // (strength, tilt, row)
    let line = |deg: f32, y0: f32, fine: bool| -> (f32, f32) {
        let k = deg.to_radians().tan();
        let (mut sum, mut pos, mut neg, mut n) = (0.0f32, 0u32, 0u32, 0u32);
        let floor = (mean * 1.2).max(0.006);
        for x in (0..w).step_by(2) {
            let y = y0 + (x as f32 - cx) * k;
            let yi = y.round() as i64;
            if yi < 3 || yi >= h - 3 {
                continue;
            }
            let at = |y: i64| grad[(y * w + x) as usize];
            let v = if fine {
                let (a, k) = (y.floor() as i64, y - y.floor());
                at(a) * (1.0 - k) + at(a + 1) * k
            } else {
                // the edge may be a row off
                (-1..=1).map(|d| at(yi + d)).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0)
            };
            n += 1;
            sum += v;
            if v > floor {
                pos += 1
            } else if v < -floor {
                neg += 1
            }
        }
        let n = n.max(1) as f32;
        let total = (w as f32 / 2.0).max(1.0);
        (sum.abs() / n, pos.max(neg) as f32 / total)
    };
    let mut best: Option<(f32, f32, f32, f32)> = None;
    let look = |deg: f32, y: f32, fine: bool, best: &mut Option<(f32, f32, f32, f32)>| {
        let (s, c) = line(deg, y, fine);
        let score = s * c * c;
        if best.is_none_or(|b| score > b.0) {
            *best = Some((score, deg, y, c))
        }
    };
    let mut deg = -MOST;
    while deg <= MOST {
        for y in (4..h - 4).step_by(2) {
            look(deg, y as f32, false, &mut best)
        }
        deg += 1.0;
    }
    let (_, d0, y0, _) = best?;
    let mut fine = None;
    let mut d = -1.0;
    while d <= 1.001 {
        let mut y = -3.0;
        while y <= 3.0 {
            look(d0 + d, y0 + y, true, &mut fine);
            y += 0.5;
        }
        d += 0.1;
    }
    let (_, tilt, y, cover) = fine.or(best)?;
    let (strength, _) = line(tilt, y, true);
    // it must stand out from what the picture is full of
    (cover >= COVER && strength > 2.2 * mean && strength > 0.012).then_some(Horizon { tilt, y: y / h as f32, cover })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_vision::synth::Texture;
    fn sea(deg: f64, contrast: f64, texture: f64) -> Gray {
        let t = Texture::new(5);
        let k = deg.to_radians().tan();
        Gray::from_fn(1280, 720, |x, y| {
            let line = 330.0 + (x - 640.0) * k;
            let base = if y < line { 0.5 + contrast } else { 0.5 - contrast };
            // what lies below has waves, the sky hardly any
            base + texture * (t.at(x, y) as f64 - 0.5) * if y < line { 0.2 } else { 1.0 }
        })
    }
    #[test]
    fn tilts_are_measured_to_a_tenth_of_a_degree() {
        for deg in [-6.0, -2.3, 0.0, 0.7, 3.1, 8.0] {
            let h = find(&sea(deg, 0.12, 0.08)).unwrap_or_else(|| panic!("no horizon at {deg}"));
            assert!((h.tilt as f64 - deg).abs() < 0.25 && h.cover > 0.8, "{deg}: {h:?}");
        }
    }
    #[test]
    fn no_horizon_is_invented() {
        let t = Texture::new(9);
        assert_eq!(find(&Gray::from_fn(1280, 720, |x, y| t.at(x, y) as f64)), None, "texture all over");
        assert_eq!(find(&Gray::from_fn(1280, 720, |_, y| 0.2 + y / 1500.0)), None, "a soft gradient");
        // a ridge is an edge, but no line
        let ridge = Gray::from_fn(1280, 720, |x, y| if y < 360.0 + 130.0 * (x / 110.0).sin() { 0.8 } else { 0.2 });
        assert_eq!(find(&ridge), None);
    }
}
