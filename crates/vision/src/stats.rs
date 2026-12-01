//! Color of a shot in numbers, for matching it to another one: tone in stops, casts, saturation, hues, and what skin, sky and foliage look like.
//! Measurement only; nothing here changes a picture.
//!
//! Colors are measured from linear light: lightness as stops around 18 % grey, color as Oklab a and b divided by L. Dividing by L makes color
//! independent of exposure, so a match can treat the two separately.
use crate::frames::Pixels;
use crate::geom::Box2;
use pn_color::{ColorSpace, Gamut, Mat3};
use serde::{Deserialize, Serialize};

/// Linear Rec.709 -> Oklab.
pub fn oklab(c: [f64; 3]) -> [f64; 3] {
    let l = (0.4122214708 * c[0] + 0.5363325363 * c[1] + 0.0514459929 * c[2]).cbrt();
    let m = (0.2119034982 * c[0] + 0.6806995451 * c[1] + 0.1073969566 * c[2]).cbrt();
    let s = (0.0883024619 * c[0] + 0.2817188376 * c[1] + 0.6299787005 * c[2]).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}
/// Oklab -> linear Rec.709.
pub fn from_oklab(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] + 0.3963377774 * v[1] + 0.2158037573 * v[2]).powi(3);
    let m = (v[0] - 0.1055613458 * v[1] - 0.0638541728 * v[2]).powi(3);
    let s = (v[0] - 0.0894841775 * v[1] - 1.2914855480 * v[2]).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}
/// Percentiles 0.5, 1, 5, 10, 25, 50, 75, 90, 95, 99, 99.5.
pub const PERCENTILES: [f32; 11] = [0.005, 0.01, 0.05, 0.10, 0.25, 0.50, 0.75, 0.90, 0.95, 0.99, 0.995];

/// Pixels that belong together.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    /// Share of the picture.
    pub share: f32,
    /// How sure it is that these pixels are what they are taken for, 0..1.
    pub confidence: f32,
    /// Stops around middle grey: 10th, 50th, 90th percentile.
    pub stops: [f32; 3],
    /// Median color (a / L, b / L) and its spread (median absolute deviation).
    pub ab: [f32; 2],
    pub spread: [f32; 2],
    /// Degrees and length of `ab`.
    pub hue: f32,
    pub chroma: f32,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    /// Lower and upper limit, stops.
    pub range: [f32; 2],
    pub share: f32,
    /// Median color of everything, and of what is nearly neutral (the cast).
    pub ab: [f32; 2],
    pub cast: [f32; 2],
    pub chroma: f32,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hue {
    pub share: f32,
    pub chroma: f32,
    pub stops: f32,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColorStats {
    /// Pixels measured.
    pub samples: u32,
    /// Stops around middle grey at `PERCENTILES`.
    pub tone: [f32; 11],
    /// Robust mean and covariance of (stops, a / L, b / L), clipped and extreme pixels left out: enough for a linear (Monge-Kantorovich) match.
    pub mean: [f32; 3],
    pub covariance: [[f32; 3]; 3],
    /// Chroma at `PERCENTILES`.
    pub chroma: [f32; 11],
    /// Deep shadows, shadows, midtones, highlights, bright highlights.
    pub zones: [Zone; 5],
    /// Cast of what should be neutral, and how much evidence there is for it (0..1).
    pub cast: [f32; 2],
    pub cast_confidence: f32,
    /// 24 hue bins of 15 degrees, starting at a > 0 (pinkish red).
    pub hues: Vec<Hue>,
    pub skin: Option<Region>,
    pub sky: Option<Region>,
    pub foliage: Option<Region>,
    /// Share of pixels at the upper and lower end of the encoding.
    pub clipped_high: f32,
    pub clipped_low: f32,
}

#[derive(Copy, Clone)]
struct Px {
    stops: f32,
    ab: [f32; 2],
    weight: f32,
}
impl Px {
    fn chroma(&self) -> f32 {
        self.ab[0].hypot(self.ab[1])
    }
    fn hue(&self) -> f32 {
        self.ab[1].atan2(self.ab[0]).to_degrees().rem_euclid(360.0)
    }
}
/// Per channel in code values: one blown channel already shifts the color.
fn top(c: &[f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2])
}
const LO: f32 = -10.0;
const HI: f32 = 8.0;

/// Collects frames of one shot.
pub struct StatsBuilder {
    to709: Mat3,
    space: ColorSpace,
    px: Vec<Px>,
    skin: Vec<(Px, f32)>,
    sky: Vec<Px>,
    foliage: Vec<Px>,
    total: u64,
    high: u64,
    low: u64,
    faces: u32,
}
impl StatsBuilder {
    /// `space`: what the pixel values mean (camera space of the footage, or the display space of rendered frames).
    pub fn new(space: ColorSpace) -> StatsBuilder {
        StatsBuilder {
            to709: space.gamut.to(Gamut::Rec709),
            space,
            px: vec![],
            skin: vec![],
            sky: vec![],
            foliage: vec![],
            total: 0,
            high: 0,
            low: 0,
            faces: 0,
        }
    }
    /// One frame; a few hundred pixels wide is plenty. `faces`: face boxes, when known they decide what skin looks like.
    pub fn add(&mut self, p: &Pixels, faces: &[Box2]) {
        let (w, h) = (p.w as usize, p.h as usize);
        if w < 4 || h < 4 {
            return;
        }
        let all: Vec<Px> =
            p.px.iter()
                .map(|c| {
                    let lin = self.to709.apply(c.map(|v| self.space.tf.decode(v as f64)));
                    let y = 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
                    let stops = ((y.max(1e-6) / 0.18).log2() as f32).clamp(LO, HI);
                    let l = oklab(lin);
                    let k = l[0].max(0.02);
                    Px { stops, ab: [(l[1] / k) as f32, (l[2] / k) as f32], weight: 1.0 }
                })
                .collect();
        self.total += all.len() as u64;
        let white = self.white(p);
        let high = |c: &[f32; 3]| top(c) >= white;
        let floor = self.floor();
        let low = |c: &[f32; 3]| c.iter().all(|v| *v <= floor);
        for c in &p.px {
            self.high += high(c) as u64;
            self.low += low(c) as u64;
        }
        self.px.extend(all.iter().zip(&p.px).filter(|(_, c)| !high(c) && !low(c)).map(|(p, _)| *p));
        // ---- texture: difference to the neighbours in stops
        let rough = |x: usize, y: usize| {
            let c = all[y * w + x].stops;
            [(x.max(1) - 1, y), ((x + 1).min(w - 1), y), (x, y.max(1) - 1), (x, (y + 1).min(h - 1))]
                .iter()
                .map(|(i, j)| (all[j * w + i].stops - c).abs())
                .sum::<f32>()
                / 4.0
        };
        // ---- skin: from the faces when there are any, else by color alone with little confidence
        let mut model: Vec<Px> = vec![];
        for f in faces {
            self.faces += 1;
            let (c, rx, ry) = (f.center(), f.w * 0.32, f.h * 0.36);
            for y in 0..h {
                for x in 0..w {
                    let (u, v) = (((x as f32 + 0.5) / w as f32 - c[0]) / rx.max(1e-4), ((y as f32 + 0.5) / h as f32 - c[1]) / ry.max(1e-4));
                    if u * u + v * v < 1.0 {
                        model.push(all[y * w + x]);
                    }
                }
            }
        }
        if model.len() >= 12 {
            let (ab, dev) = center(&model);
            let own: Vec<Px> =
                model.iter().filter(|p| (0..2).all(|k| (p.ab[k] - ab[k]).abs() < 3.0 * dev[k].max(0.008))).copied().collect();
            // the rest of the skin in the picture: same color, plausible light
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for p in &own {
                (lo, hi) = (lo.min(p.stops), hi.max(p.stops));
            }
            self.skin.extend(
                all.iter()
                    .filter(|p| {
                        (0..2).all(|k| (p.ab[k] - ab[k]).abs() < 2.5 * dev[k].max(0.008)) && p.stops > lo - 1.0 && p.stops < hi + 1.0
                    })
                    .map(|p| (*p, 1.0)),
            );
        } else {
            self.skin.extend(
                all.iter()
                    .filter(|p| (25.0..80.0).contains(&p.hue()) && (0.035..0.20).contains(&p.chroma()) && p.stops > -4.0)
                    .map(|p| (*p, 0.25)),
            );
        }
        // ---- sky: grown from the top edge over smooth, bluish or bright neutral pixels
        let skyish =
            |p: &Px| ((195.0..285.0).contains(&p.hue()) && p.chroma() > 0.015 && p.stops > -2.5) || (p.chroma() < 0.03 && p.stops > 1.0);
        let mut reached = vec![false; w * h];
        let mut stack: Vec<usize> = (0..w).filter(|x| skyish(&all[*x]) && rough(*x, 0) < 0.25).collect();
        stack.iter().for_each(|i| reached[*i] = true);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y + 1), (x, y.wrapping_sub(1))] {
                if nx < w
                    && ny < h
                    && !reached[ny * w + nx]
                    && skyish(&all[ny * w + nx])
                    && rough(nx, ny) < 0.25
                    && (all[ny * w + nx].stops - all[i].stops).abs() < 0.5
                {
                    reached[ny * w + nx] = true;
                    stack.push(ny * w + nx);
                }
            }
        }
        let n = reached.iter().filter(|r| **r).count();
        // a strip along the edge is not a sky
        if n * 25 > w * h {
            self.sky.extend((0..w * h).filter(|i| reached[*i]).map(|i| all[i]));
        }
        // ---- foliage: yellow-green to green, with texture
        self.foliage.extend(
            (0..w * h)
                .filter(|i| {
                    let p = &all[*i];
                    (100.0..160.0).contains(&p.hue()) && p.chroma() > 0.04 && p.stops > -6.0 && rough(i % w, i / w) > 0.04
                })
                .map(|i| all[i]),
        );
    }
    /// Code value from which pixels of a picture are blown out. Linear light and PQ have no end a camera could reach. What is made for a display ends
    /// at its white. Where a sensor ends in a log picture depends on camera and sensitivity; but there its values pile up, and nothing lies above.
    fn white(&self, p: &Pixels) -> f32 {
        use pn_color::Transfer::*;
        const END: f32 = 0.985;
        let tf = self.space.tf;
        let from = match tf {
            Linear | Pq => return f32::INFINITY,
            // within a stop of where cameras are known to clip
            _ => match tf.sensor_clip() {
                Some(c) => tf.encode(c * 0.5) as f32,
                None if tf.is_log() => 0.85,
                None => return END,
            },
        };
        const BINS: usize = 320;
        const WIDTH: f32 = 1.25 / BINS as f32;
        let mut h = [0u32; BINS];
        p.px.iter().for_each(|c| h[((top(c) / WIDTH) as usize).min(BINS - 1)] += 1);
        let n = p.px.len() as f32;
        // the highest values, but for a few outliers
        let mut above = 0;
        let Some(last) = (0..BINS).rev().find(|b| {
            above += h[*b];
            above as f32 > n * 5e-4
        }) else {
            return END;
        };
        let share = |b: std::ops::Range<usize>| b.clone().map(|b| h[b]).sum::<u32>() as f32 / n / b.len() as f32;
        let edge = (last.saturating_sub(1)) as f32 * WIDTH;
        let pile = share(last.saturating_sub(1)..last + 1);
        // a slope that ends at its brightest place falls off evenly
        let before = share(last.saturating_sub(7)..last.saturating_sub(1).max(last.saturating_sub(7) + 1));
        if edge >= from && pile > 0.002 && pile > before * 3.0 { edge.min(END) } else { END }
    }
    /// Code value that counts as black.
    fn floor(&self) -> f32 {
        if self.space.tf.is_log() { (self.space.tf.encode(0.0) as f32 + 0.004).max(0.004) } else { 0.004 }
    }
    pub fn finish(self) -> ColorStats {
        let n = self.px.len();
        let mut s = ColorStats { samples: n as u32, hues: vec![Hue::default(); 24], ..Default::default() };
        if self.total > 0 {
            s.clipped_high = self.high as f32 / self.total as f32;
            s.clipped_low = self.low as f32 / self.total as f32;
        }
        if n == 0 {
            return s;
        }
        s.tone = percentiles(self.px.iter().map(|p| p.stops).collect());
        s.chroma = percentiles(self.px.iter().map(|p| p.chroma()).collect());
        // robust moments: the middle 96 % of tone and 98 % of chroma
        let (lo, hi, top) = (s.tone[1], s.tone[9], s.chroma[9].max(0.01) * 1.2);
        let used: Vec<&Px> = self.px.iter().filter(|p| p.stops >= lo && p.stops <= hi && p.chroma() <= top).collect();
        let vec = |p: &Px| [p.stops as f64, p.ab[0] as f64, p.ab[1] as f64];
        let m = used.len().max(1) as f64;
        let mean: [f64; 3] = std::array::from_fn(|k| used.iter().map(|p| vec(p)[k]).sum::<f64>() / m);
        s.mean = mean.map(|v| v as f32);
        s.covariance = std::array::from_fn(|a| {
            std::array::from_fn(|b| (used.iter().map(|p| (vec(p)[a] - mean[a]) * (vec(p)[b] - mean[b])).sum::<f64>() / m) as f32)
        });
        // ---- zones
        let limits = [LO, -4.0, -1.5, 1.0, 2.5, HI];
        for (k, z) in s.zones.iter_mut().enumerate() {
            let v: Vec<Px> = self.px.iter().filter(|p| p.stops >= limits[k] && p.stops < limits[k + 1]).copied().collect();
            z.range = [limits[k], limits[k + 1]];
            z.share = v.len() as f32 / n as f32;
            if v.len() >= 20 {
                z.ab = center(&v).0;
                z.chroma = z.ab[0].hypot(z.ab[1]);
                z.cast = neutral(&v).0;
            }
        }
        let (cast, sure) = neutral(&self.px);
        (s.cast, s.cast_confidence) = (cast, sure);
        // ---- hues, weighted by how colorful a pixel is
        let mut sum = vec![(0f64, 0f64, 0f64); 24];
        for p in &self.px {
            let c = p.chroma() as f64;
            if c > 0.01 {
                let b = &mut sum[(p.hue() / 15.0) as usize % 24];
                b.0 += c * p.weight as f64;
                b.1 += c * c;
                b.2 += c * p.stops as f64;
            }
        }
        let total: f64 = sum.iter().map(|b| b.0).sum::<f64>().max(1e-9);
        for (h, b) in s.hues.iter_mut().zip(&sum) {
            if b.0 > 1e-9 {
                *h = Hue { share: (b.0 / total) as f32, chroma: (b.1 / b.0) as f32, stops: (b.2 / b.0) as f32 };
            }
        }
        // ---- regions
        let frames = self.total as f32;
        let weight = self.skin.iter().map(|s| s.1).sum::<f32>() / self.skin.len().max(1) as f32;
        let skin: Vec<Px> = self.skin.iter().map(|s| s.0).collect();
        s.skin = region(&skin, frames, 0.003, weight);
        s.sky = region(&self.sky, frames, 0.03, 0.8);
        s.foliage = region(&self.foliage, frames, 0.03, 0.7);
        s
    }
}
fn percentiles(mut v: Vec<f32>) -> [f32; 11] {
    v.sort_by(f32::total_cmp);
    PERCENTILES.map(|q| v[((v.len() - 1) as f32 * q).round() as usize])
}
fn median(mut v: Vec<f32>) -> f32 {
    let m = v.len() / 2;
    *v.select_nth_unstable_by(m, f32::total_cmp).1
}
/// Median color and median absolute deviation.
fn center(v: &[Px]) -> ([f32; 2], [f32; 2]) {
    let m: [f32; 2] = std::array::from_fn(|k| median(v.iter().map(|p| p.ab[k]).collect()));
    (m, std::array::from_fn(|k| median(v.iter().map(|p| (p.ab[k] - m[k]).abs()).collect())))
}
/// Color of what is nearly neutral, found by narrowing down around the densest low-chroma color; and how much there is of it.
fn neutral(v: &[Px]) -> ([f32; 2], f32) {
    let mut c = [0.0f32; 2];
    // greys are where the colors of a picture crowd together near the axis: start wide, so that a strong cast is still found
    let mut near: Vec<Px> = vec![];
    for r in [0.10f32, 0.06, 0.035, 0.025, 0.025] {
        near = v.iter().filter(|p| (p.ab[0] - c[0]).hypot(p.ab[1] - c[1]) < r).copied().collect();
        if near.len() < 20 {
            return (c, 0.0);
        }
        c = center(&near).0;
    }
    (c, (near.len() as f32 / v.len() as f32 * 4.0).min(1.0))
}
fn region(v: &[Px], total: f32, least: f32, confidence: f32) -> Option<Region> {
    let share = v.len() as f32 / total.max(1.0);
    if share < least || v.len() < 24 {
        return None;
    }
    let (ab, spread) = center(v);
    let t = percentiles(v.iter().map(|p| p.stops).collect());
    Some(Region {
        share,
        confidence,
        stops: [t[3], t[5], t[7]],
        ab,
        spread,
        hue: ab[1].atan2(ab[0]).to_degrees().rem_euclid(360.0),
        chroma: ab[0].hypot(ab[1]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_color::space;
    fn picture(w: u32, h: u32, f: impl Fn(f32, f32) -> [f64; 3], s: ColorSpace) -> Pixels {
        // scene linear Rec.709 -> code values of the space
        let m = Gamut::Rec709.to(s.gamut);
        let px = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                m.apply(f(x, y)).map(|v| s.tf.encode(v) as f32)
            })
            .collect();
        Pixels { w, h, px }
    }
    fn noise(x: f32, y: f32) -> f64 {
        ((x as f64 * 127.1 + y as f64 * 311.7).sin() * 43758.5453).fract().abs()
    }
    /// A landscape: sky above, grass below, grey rocks, a face-colored patch.
    fn scene(x: f32, y: f32) -> [f64; 3] {
        let n = noise(x, y);
        if y < 0.4 {
            let k = 0.55 + 0.5 * y as f64;
            return [0.16 * k, 0.30 * k, 0.62 * k];
        }
        if (0.42..0.58).contains(&x) && (0.5..0.8).contains(&y) {
            return [0.42, 0.25, 0.18].map(|v| v * (0.7 + 0.3 * (x as f64 - 0.42) / 0.16));
        }
        if x > 0.75 && y > 0.6 {
            return [0.18 * (0.6 + 0.8 * n); 3];
        }
        [0.06, 0.13, 0.025].map(|v| v * (0.35 + 1.3 * n))
    }
    fn stats(space_id: &str, f: impl Fn(f32, f32) -> [f64; 3], faces: &[Box2]) -> ColorStats {
        let s = space(space_id);
        let mut b = StatsBuilder::new(s);
        b.add(&picture(192, 108, f, s), faces);
        b.finish()
    }
    const FACE: Box2 = Box2 { x: 0.43, y: 0.5, w: 0.14, h: 0.3 };
    #[test]
    fn oklab_round_trips() {
        for c in [[0.1, 0.5, 0.9], [1.0, 1.0, 1.0], [0.3, 0.02, 0.0]] {
            let r = from_oklab(oklab(c));
            assert!((0..3).all(|k| (r[k] - c[k]).abs() < 1e-5), "{r:?}");
        }
        let w = oklab([1.0; 3]);
        assert!((w[0] - 1.0).abs() < 1e-4 && w[1].abs() < 1e-4 && w[2].abs() < 1e-4);
    }
    #[test]
    fn the_same_scene_gives_the_same_numbers_in_every_camera_space() {
        let a = stats("slog3", scene, &[FACE]);
        for id in ["nlog", "dlog-dgamut", "applelog", "logc3"] {
            let b = stats(id, scene, &[FACE]);
            for k in 2..9 {
                assert!((a.tone[k] - b.tone[k]).abs() < 0.03, "{id} tone {k}: {} {}", a.tone[k], b.tone[k]);
            }
            assert!((0..2).all(|k| (a.cast[k] - b.cast[k]).abs() < 0.004), "{id}: {:?} {:?}", a.cast, b.cast);
            let (p, q) = (a.skin.unwrap(), b.skin.unwrap());
            assert!((p.hue - q.hue).abs() < 1.5 && (p.chroma - q.chroma).abs() < 0.005, "{id}");
        }
    }
    #[test]
    fn exposure_moves_tone_only_and_white_balance_moves_color_only() {
        let a = stats("slog3", scene, &[FACE]);
        let up = stats("slog3", |x, y| scene(x, y).map(|v| v * 2.0), &[FACE]);
        for k in 3..8 {
            assert!((up.tone[k] - a.tone[k] - 1.0).abs() < 0.05, "{} {}", up.tone[k], a.tone[k]);
        }
        assert!((0..2).all(|k| (up.cast[k] - a.cast[k]).abs() < 0.004 && (up.mean[k + 1] - a.mean[k + 1]).abs() < 0.006));
        // warmer light
        let warm = stats(
            "slog3",
            |x, y| {
                let c = scene(x, y);
                [c[0] * 1.12, c[1], c[2] * 0.82]
            },
            &[FACE],
        );
        assert!(warm.cast[1] > a.cast[1] + 0.015, "{:?} {:?}", warm.cast, a.cast);
        assert!((warm.tone[5] - a.tone[5]).abs() < 0.12);
        assert!(a.cast_confidence > 0.1 && a.cast[0].hypot(a.cast[1]) < 0.012, "{:?} {}", a.cast, a.cast_confidence);
    }
    #[test]
    fn skin_sky_and_foliage_are_found_where_they_are() {
        let s = stats("slog3", scene, &[FACE]);
        let (skin, sky, leaf) = (s.skin.unwrap(), s.sky.unwrap(), s.foliage.unwrap());
        assert!((skin.share - 0.048).abs() < 0.02 && (20.0..70.0).contains(&skin.hue) && skin.confidence > 0.9, "{skin:?}");
        assert!((sky.share - 0.4).abs() < 0.04 && (230.0..280.0).contains(&sky.hue), "{sky:?}");
        assert!(leaf.share > 0.3 && (110.0..150.0).contains(&leaf.hue), "{leaf:?}");
        assert!(skin.stops[1] > leaf.stops[1]);
        // without faces skin is only a guess, without sky there is none
        let g = stats("slog3", |x, y| scene(x, 0.42 + y * 0.58), &[]);
        assert!(g.sky.is_none() && g.skin.is_none_or(|s| s.confidence < 0.3));
        assert!((s.hues.iter().map(|h| h.share).sum::<f32>() - 1.0).abs() < 1e-3);
    }
    #[test]
    fn what_is_blown_out_depends_on_the_camera() {
        // codes with a little noise: left half as given, right half a ramp from black to `to`
        let shot = |id: &str, left: f32, noise: f32, to: f32| {
            let mut r = crate::fit::Rng::new(5);
            let (w, h) = (320u32, 180u32);
            let px = (0..w * h)
                .map(|i| {
                    let x = (i % w) as f32 / w as f32;
                    let v = if x < 0.5 { left } else { 0.1 + (to - 0.1) * (x - 0.5) * 2.0 };
                    let n = |r: &mut crate::fit::Rng| v + noise * r.normal() as f32 * (v < left || x >= 0.5) as u32 as f32;
                    [n(&mut r), n(&mut r), n(&mut r)]
                })
                .collect();
            let mut b = StatsBuilder::new(space(id));
            b.add(&Pixels { w, h, px }, &[]);
            b.finish()
        };
        // the codes at which these cameras end
        for (id, code) in [("slog3-sgamut3cine", 0.94), ("nlog", 0.93), ("dlogm", 0.97), ("applelog", 0.93)] {
            let s = shot(id, code, 0.0, code - 0.1);
            assert!((s.clipped_high - 0.5).abs() < 0.03, "{id}: {}", s.clipped_high);
            // a bright picture that ends in a slope is not blown out, and neither is an even wall
            let s = shot(id, 0.4, 0.004, code - 0.02);
            assert!(s.clipped_high < 0.01, "{id} slope: {}", s.clipped_high);
            let s = shot(id, 0.6, 0.0, 0.5);
            assert!(s.clipped_high == 0.0, "{id} wall: {}", s.clipped_high);
        }
        // light has no end: a sky 3.2 stops over grey
        for id in ["linear-rec709", "acescg"] {
            let s = shot(id, 0.18 * 2f32.powf(3.2), 0.0, 0.18);
            assert!(s.clipped_high == 0.0 && (s.tone[8] - 3.2).abs() < 0.1, "{id}: {} {:?}", s.clipped_high, s.tone);
        }
        assert!((shot("srgb", 1.0, 0.0, 0.8).clipped_high - 0.5).abs() < 0.02);
    }
    #[test]
    fn clipping_and_empty_input() {
        let s = stats(
            "srgb",
            |x, _| {
                if x < 0.25 {
                    [4.0; 3]
                } else if x < 0.5 {
                    [0.0; 3]
                } else {
                    [0.18; 3]
                }
            },
            &[],
        );
        assert!((s.clipped_high - 0.25).abs() < 0.02 && (s.clipped_low - 0.25).abs() < 0.02, "{} {}", s.clipped_high, s.clipped_low);
        assert!(s.tone[5].abs() < 0.02 && s.covariance[0][0] < 1e-4);
        assert_eq!(StatsBuilder::new(space("srgb")).finish().samples, 0);
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<ColorStats>(&j).unwrap(), s);
    }
}
