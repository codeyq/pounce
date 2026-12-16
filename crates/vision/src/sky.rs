//! Where the sky is in a picture (fx-sky). Every place of a small picture is asked questions (`look`), and decisions that were made of pictures whose sky is known
//! (`trees`; examples/sky_train.rs makes them, of scenes that it draws and of stills of pn-testgen: nothing of anybody else's) say how surely it is sky; twice more,
//! with what was said of what is around it. In the whole picture the colours beside the edge decide what shows between leaves and wires.
//! `mask::segment` steadies it over time and lays its edge on that of the picture.
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;
use std::sync::OnceLock;

pub mod built;
pub mod haze;
pub mod hills;
pub mod joins;
pub mod look;
pub mod pale;
pub mod panes;
pub mod parts;
pub mod photo;
pub mod scene;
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
    let l = first(s);
    let all = stages();
    // (the sets do not hear of each other: they are asked side by side, and what they say is added in their order)
    let each: Vec<Vec<f32>> = all
        .par_chunks(STAGES)
        .map(|set| {
            let mut l = look::Looks { n: l.n, all: l.all.clone() };
            let own = l.all.len();
            let mut p = vec![];
            for (k, f) in set.iter().enumerate() {
                l.all.truncate(own);
                if k > 0 {
                    l.all.extend(again(s, &p))
                }
                p = f.sum(&l).iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()
            }
            p
        })
        .collect();
    let mut sum = vec![0f32; s.w * s.h];
    for p in &each {
        sum.iter_mut().zip(p).for_each(|(a, b)| *a += b / (all.len() / STAGES).max(1) as f32)
    }
    sum
}
/// The sky in a picture: 255 what is surely sky. Empty: there is none.
pub fn mask(p: &Picture) -> Mask {
    let none = Mask::empty(p.w, p.h);
    if p.w < 16 || p.h < 16 {
        return none;
    }
    let s = small(p);
    let (w, h) = (s.w, s.h);
    let mut p_sky = surely(&s);
    pale::lined(&s, &mut p_sky);
    panes::out(&s, &mut p_sky);
    parts::out(p, &s, &mut p_sky);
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
