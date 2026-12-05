//! Where the sky is in a picture (fx-sky). Every place of a small picture is asked questions (`look`), and decisions that were made of pictures whose sky is known
//! (`trees`; examples/sky_train.rs makes them, of scenes that it draws and of stills of pn-testgen: nothing of anybody else's) say how surely it is sky; twice more,
//! with what was said of what is around it. In the whole picture the colours beside the edge decide what shows between leaves and wires.
//! `mask::segment` steadies it over time and lays its edge on that of the picture.
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;
use std::sync::OnceLock;

pub mod look;
pub mod trees;
use look::{Around, Small, again, boxed, first, small};
use trees::Forest;

/// How much the colours say there.
const BY: f32 = 0.5;
static TREES: &[u8] = include_bytes!("sky/trees.bin");
/// Stages of one set of decisions.
pub const STAGES: usize = 3;
/// The decisions, set after set, each in the order in which its stages are asked.
pub fn stages() -> &'static [Forest] {
    static F: OnceLock<Vec<Forest>> = OnceLock::new();
    F.get_or_init(|| {
        let mut b = TREES;
        std::iter::from_fn(|| if b.is_empty() { None } else { Forest::read(&mut b) }).collect()
    })
}
/// How surely every place of a small picture is sky, 0 to 1: the mean of what each set of decisions says after its three stages.
pub fn surely(s: &Small) -> Vec<f32> {
    let mut l = first(s);
    let own = l.all.len();
    let all = stages();
    let mut sum = vec![0f32; s.w * s.h];
    for set in all.chunks(STAGES) {
        let mut p = vec![];
        for (k, f) in set.iter().enumerate() {
            l.all.truncate(own);
            if k > 0 {
                l.all.extend(again(s, &p))
            }
            p = f.sum(&l).iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()
        }
        sum.iter_mut().zip(&p).for_each(|(a, b)| *a += b / (all.len() / STAGES).max(1) as f32)
    }
    sum
}
/// How sure something has to be to be where the sky is followed from, and how little is enough where it goes on smoothly.
const FROM: f32 = 0.82;
const ON: f32 = 0.07;
/// What was said of a photo, looked at as a whole: clouds and a bright horizon are sky where it goes over into them; what is half sure, has no way to the sky and a
/// colour that it has nowhere (grass in the sun) is none.
fn followed(s: &Small, p: &[f32]) -> Vec<f32> {
    let (w, h) = (s.w, s.h);
    let mut sky = vec![false; w * h];
    let mut todo: Vec<usize> = (0..w * h).filter(|i| p[*i] > FROM).collect();
    todo.iter().for_each(|i| sky[*i] = true);
    while let Some(i) = todo.pop() {
        let (x, y) = (i % w, i / w);
        for (ok, n) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
            if !ok || sky[n] || p[n] < ON {
                continue;
            }
            let (a, b) = (s.c[i], s.c[n]);
            let far = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
            // (half sure: a step as of the edge of a cloud; hardly sure: hardly one)
            if far < 0.02 + 0.14 * p[n] {
                sky[n] = true;
                todo.push(n)
            }
        }
    }
    let cell = |c: &[f32; 3]| c.map(|v| (v * 14.0) as i32);
    let has: std::collections::HashSet<[i32; 3]> = (0..w * h).filter(|i| sky[*i]).map(|i| cell(&s.c[i])).collect();
    let near = |c: [i32; 3]| (-1..=1).any(|i| (-1..=1).any(|j| (-1..=1).any(|k| has.contains(&[c[0] + i, c[1] + j, c[2] + k]))));
    (0..w * h).map(|i| if sky[i] { p[i].max(0.93) } else if near(cell(&s.c[i])) { p[i] } else { p[i] * 0.3 }).collect()
}
/// The sky in a picture: 255 what is surely sky. Empty: there is none.
pub fn mask(p: &Picture) -> Mask {
    of(p, false)
}
/// The sky in a photograph.
pub fn photo(p: &Picture) -> Mask {
    of(p, true)
}
fn of(p: &Picture, photo: bool) -> Mask {
    let none = Mask::empty(p.w, p.h);
    if p.w < 16 || p.h < 16 {
        return none;
    }
    let s = small(p);
    let (w, h) = (s.w, s.h);
    let mut p_sky = surely(&s);
    if photo {
        p_sky = followed(&s, &p_sky)
    }
    let area = p_sky.iter().filter(|v| **v > 0.5).count() as f32 / p_sky.len().max(1) as f32;
    if area < 0.01 {
        return none;
    }
    // in the whole picture: what shows between leaves and wires, and they themselves, by their colours, where what was said of it is not sure or lies beside the other side
    let here = Around::new(&s, &p_sky, (h / 12).max(2));
    let wide = Mask { w: w as u32, h: h as u32, v: boxed(&p_sky, w, h, (h / 60).max(1), (h / 60).max(1)).iter().map(|v| (v * 255.0).round() as u8).collect() };
    let soft = Mask { w: w as u32, h: h as u32, v: p_sky.iter().map(|v| (v * 255.0).round() as u8).collect() };
    let logit = |v: f32| (v.clamp(0.012, 0.988) / (1.0 - v.clamp(0.012, 0.988))).ln();
    let v = (0..p.w * p.h)
        .into_par_iter()
        .map(|i| {
            let uv = [((i % p.w) as f32 + 0.5) / p.w as f32, ((i / p.w) as f32 + 0.5) / p.h as f32];
            let q = i as usize * 4;
            let c = [p.bgra[q + 2], p.bgra[q + 1], p.bgra[q]].map(|v| v as f32 / 255.0);
            let (at, near) = (soft.at(uv), wide.at(uv));
            let open = (4.0 * near * (1.0 - near)).min(1.0);
            let e = logit(at) + if open > 0.02 { BY * open * here.says(c, uv) } else { 0.0 };
            (255.0 / (1.0 + (-1.5 * e).exp())).round() as u8
        })
        .collect();
    Mask { w: p.w, h: p.h, v }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A cloud that goes over into the sky is sky though it is only half sure; a meadow as sure as it, far away and of its own colour, is none.
    #[test]
    fn clouds_are_sky_and_meadows_are_not() {
        let (w, h) = (128u32, 128u32);
        let at = |i: u32| ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        let cloud = |x: f32, y: f32| (1.0 - ((x - 64.0).hypot(y - 30.0) - 10.0) / 12.0).clamp(0.0, 1.0);
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = at(i);
                let k = cloud(x, y);
                let c = if y < 60.0 { [0.25 + 0.65 * k, 0.45 + 0.45 * k, 0.85 + 0.05 * k] } else if y < 90.0 { [0.08, 0.1, 0.06] } else { [0.4, 0.6, 0.15] };
                c.map(|v| (v * 255.0) as u8)
            })
            .collect();
        let s = small(&Picture::from_rgb(w, h, &rgb));
        let n = s.w as f32 / w as f32;
        let said: Vec<f32> = (0..s.w * s.h)
            .map(|i| {
                let (x, y) = (((i % s.w) as f32 + 0.5) / n, ((i / s.w) as f32 + 0.5) / n);
                if y < 60.0 { 0.95 - 0.55 * cloud(x, y) } else if y < 90.0 { 0.01 } else { 0.4 }
            })
            .collect();
        let v = followed(&s, &said);
        let get = |x: f32, y: f32| v[(y * n) as usize * s.w + (x * n) as usize];
        assert!(get(64.0, 30.0) > 0.9, "the cloud: {}", get(64.0, 30.0));
        assert!(get(64.0, 110.0) < 0.15, "the meadow: {}", get(64.0, 110.0));
        assert!(get(64.0, 75.0) < 0.05, "the trees between them");
    }
}
