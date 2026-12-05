//! Parts of faces as masks: skin, eyes, brows, lips and teeth, from the points that the system finds on a face. What lies over the skin (hair, glasses) and between
//! the lips is told by its colour; the edges are laid on those of the picture by `finish`.
use super::{Mask, Subject};
use crate::frames::Picture;
use crate::landmarks::{self as lm, Part};
use pn_base::*;
use rayon::prelude::*;

/// Places of a picture in its pixels.
type P = [f32; 2];
fn mid(v: &[P]) -> P {
    let n = v.len().max(1) as f32;
    [v.iter().map(|p| p[0]).sum::<f32>() / n, v.iter().map(|p| p[1]).sum::<f32>() / n]
}
fn add(a: P, b: P, k: f32) -> P {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
/// How far a place is inside of a closed line (negative: outside), in pixels.
fn depth(q: P, v: &[P]) -> f32 {
    let (mut d, mut inside) = (f32::MAX, false);
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        d = d.min(super::away(q, a, b));
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside
        }
    }
    if inside { d } else { -d }
}
fn soft(d: f32, rim: f32) -> f32 {
    (d / rim.max(1.0) + 0.5).clamp(0.0, 1.0)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
struct Face {
    p: Vec<P>,
    /// Between the eyes; from one to the other; down the face (as long).
    eyes: P,
    across: P,
    down: P,
}
impl Face {
    fn of(p: &[[f32; 2]], w: f32, h: f32) -> Face {
        let p: Vec<P> = p.iter().map(|v| [v[0] * w, v[1] * h]).collect();
        let get = |q: &Part| mid(&p[q.0..q.0 + q.1]);
        let (a, b) = (get(&lm::LEFT_EYE), get(&lm::RIGHT_EYE));
        let across = [b[0] - a[0], b[1] - a[1]];
        Face { eyes: mid(&[a, b]), across, down: [-across[1], across[0]], p }
    }
    fn part(&self, q: &Part) -> &[P] {
        &self.p[q.0..q.0 + q.1]
    }
    /// Distance of the eyes.
    fn unit(&self) -> f32 {
        self.across[0].hypot(self.across[1]).max(1.0)
    }
    /// The whole face: its contour, and over the brows as high as a forehead is.
    fn outline(&self) -> Vec<P> {
        let mut v = self.part(&lm::CONTOUR).to_vec();
        let (l, r) = (v[0], v[v.len() - 1]);
        let (c, half) = (mid(&[l, r]), [(r[0] - l[0]) * 0.5, (r[1] - l[1]) * 0.5]);
        // up from where the contour ends: as far as the brows are from the tip of the nose
        let brows = mid(&[mid(self.part(&lm::LEFT_BROW)), mid(self.part(&lm::RIGHT_BROW))]);
        let along = |p: P| ((p[0] - c[0]) * self.down[0] + (p[1] - c[1]) * self.down[1]) / self.unit();
        let up = -(along(brows) - 0.72 * self.unit()).min(-0.5 * self.unit());
        let dir = [-self.down[0] / self.unit(), -self.down[1] / self.unit()];
        v.extend((1..12).map(|i| {
            let a = std::f32::consts::PI * i as f32 / 12.0;
            add(add(c, half, a.cos()), dir, up * a.sin())
        }));
        v
    }
}
/// Colour without brightness, and brightness (0..1).
fn colour(p: &Picture, x: u32, y: u32) -> [f32; 3] {
    let q = ((y.min(p.h - 1) * p.w + x.min(p.w - 1)) * 4) as usize;
    let [b, g, r] = [0, 1, 2].map(|k| p.bgra[q + k] as f32 / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let n = (r + g + b).max(0.06);
    [r / n, b / n, y]
}
/// Mean and spread of what lies around some places.
fn typical(p: &Picture, at: &[P], r: f32) -> ([f32; 3], [f32; 3]) {
    let mut v: Vec<[f32; 3]> = vec![];
    for c in at {
        for j in -6..=6 {
            for i in -6..=6 {
                let q = [c[0] + i as f32 * r / 6.0, c[1] + j as f32 * r / 6.0];
                if q[0] >= 0.0 && q[1] >= 0.0 && q[0] < p.w as f32 && q[1] < p.h as f32 {
                    v.push(colour(p, q[0] as u32, q[1] as u32))
                }
            }
        }
    }
    let one = |k: usize| {
        let mut x: Vec<f32> = v.iter().map(|c| c[k]).collect();
        x.sort_by(f32::total_cmp);
        let of = |q: f32| x.get((x.len() as f32 * q) as usize).copied().unwrap_or(0.0);
        (of(0.5), (of(0.84) - of(0.16)) * 0.5)
    };
    let a = [one(0), one(1), one(2)];
    (a.map(|x| x.0), a.map(|x| x.1))
}
/// One mask per face.
pub(super) fn find(p: &Picture, of: Subject) -> Result<Vec<Mask>> {
    Ok(lm::look(p)?.iter().map(|f| one(p, &Face::of(f, p.w as f32, p.h as f32), of)).collect())
}
fn one(p: &Picture, f: &Face, of: Subject) -> Mask {
    let u = f.unit();
    let rim = (u * 0.02).max(1.5);
    let eyes = [f.part(&lm::LEFT_EYE), f.part(&lm::RIGHT_EYE)];
    let brows = [f.part(&lm::LEFT_BROW), f.part(&lm::RIGHT_BROW)];
    let (lips, mouth) = (f.part(&lm::LIPS), f.part(&lm::MOUTH));
    let line = |q: P, v: &[P]| v.windows(2).map(|s| super::away(q, s[0], s[1])).fold(f32::MAX, f32::min);
    let brow = |q: P| brows.iter().map(|b| soft(u * 0.11 - line(q, b), rim * 2.0)).fold(0.0, f32::max);
    let inside = |q: P, v: &[P], grow: f32| soft(depth(q, v) + grow, rim);
    let face = f.outline();
    let area: Vec<P> = match of {
        Subject::FaceSkin => face.clone(),
        Subject::Eyes => eyes.concat(),
        Subject::Brows => brows.concat(),
        _ => lips.to_vec(),
    };
    // skin is what the cheeks and the forehead are
    let cheeks: Vec<P> = eyes.iter().map(|e| add(mid(e), f.down, 0.5)).chain([add(f.eyes, f.down, -0.45)]).collect();
    let (is, by) = typical(p, &cheeks[..2], u * 0.16);
    let edge = |k: usize, m: fn(f32, f32) -> f32, s: f32, d: f32| area.iter().map(|p| p[k]).fold(s, m) + d;
    let wide = u * 0.15 + 2.0;
    let (x0, x1) = (edge(0, f32::min, f32::MAX, -wide).max(0.0) as u32, edge(0, f32::max, 0.0, wide).clamp(0.0, p.w as f32) as u32);
    let (y0, y1) = (edge(1, f32::min, f32::MAX, -wide).max(0.0) as u32, edge(1, f32::max, 0.0, wide).clamp(0.0, p.h as f32) as u32);
    let mut m = Mask::empty(p.w, p.h);
    // how bright what is between the lips is, where it is brightest
    let top = {
        let mut v: Vec<f32> = vec![];
        for y in (y0..y1).step_by(2) {
            v.extend((x0..x1).step_by(2).filter(|x| depth([*x as f32, y as f32], mouth) > 0.0).map(|x| colour(p, x, y)[2]))
        }
        v.sort_by(f32::total_cmp);
        v.get(v.len() * 9 / 10).copied().unwrap_or(1.0)
    };
    m.v.par_chunks_mut(p.w as usize).enumerate().filter(|r| (y0..y1).contains(&(r.0 as u32))).for_each(|(y, row)| {
        for x in x0..x1 {
            let q = [x as f32 + 0.5, y as f32 + 0.5];
            let v = match of {
                Subject::Eyes => eyes.iter().map(|e| inside(q, e, u * 0.01)).fold(0.0, f32::max),
                // hair is darker than the skin around it
                Subject::Brows => {
                    let a = brow(q);
                    a * if a > 0.0 { 1.0 - smooth(0.5, 0.85, colour(p, x, y as u32)[2] / is[2].max(0.02)) } else { 0.0 }
                }
                Subject::Lips => inside(q, lips, 0.0) * (1.0 - inside(q, mouth, 0.0)),
                Subject::Teeth => {
                    let a = inside(q, mouth, u * 0.01);
                    let c = if a > 0.0 { colour(p, x, y as u32) } else { [0.0; 3] };
                    // bright, and of less colour than the lips
                    a * smooth(0.45, 0.7, c[2] / top.max(0.05)) * (1.0 - smooth(0.42, 0.5, c[0]))
                }
                _ => {
                    let a = inside(q, &face, 0.0);
                    if a <= 0.0 {
                        continue;
                    }
                    let c = colour(p, x, y as u32);
                    // hair, frames of glasses and shade without colour are another colour, or much darker
                    let off = ((c[0] - is[0]) / (by[0] * 5.0 + 0.035)).hypot((c[1] - is[1]) / (by[1] * 5.0 + 0.035));
                    let skin = (1.0 - smooth(0.7, 1.3, off)) * smooth(0.22, 0.42, c[2] / is[2].max(0.02));
                    let other = eyes.iter().map(|e| inside(q, e, u * 0.02)).fold(brow(q).max(inside(q, lips, u * 0.01)), f32::max);
                    a * skin * (1.0 - other)
                }
            };
            row[x as usize] = (v * 255.0).round() as u8
        }
    });
    m
}
