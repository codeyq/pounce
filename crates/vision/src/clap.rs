//! The clap of a slate in the picture: the first frame in which its sticks are closed.
//!
//! The sticks lie over what is written on the slate. What moves there and not on the slate itself is them; they close fast and stand still from one frame to the next.
//! A hand that holds the slate moves both (that is taken out); whoever takes it away as well. They open before they close, so it is the last time that they stop.
use crate::frames::*;
use crate::geom::Box2;
use crate::image::Gray;
use crate::text::Slate;
use pn_base::*;
use pn_media::VideoSource;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clap {
    /// The first frame in which they are closed.
    pub frame: i64,
    /// 0 to 1.
    pub confidence: f32,
}
/// Pixels of the longest side that are looked at.
const SIZE: u32 = 480;
/// What the sticks have to move at least (of white, mean over where they are), and how much more than the slate.
const MOVES: f32 = 0.006;
const MORE: f32 = 2.0;
/// The slate is there while what is written on it looks like it did when it was read.
const THERE: f32 = 0.5;
/// Cells of the slate, for knowing it again: so large that a hand that trembles changes little of them.
const PATCH: (usize, usize) = (16, 8);

/// What a frame has of both.
struct Seen {
    frame: i64,
    sticks: f32,
    slate: f32,
    patch: Vec<f32>,
}
fn pixels(g: &Gray, b: &Box2) -> (usize, usize, usize, usize) {
    let c = b.clamped();
    let x = |v: f32| ((v * g.w as f32) as usize).min(g.w);
    let y = |v: f32| ((v * g.h as f32) as usize).min(g.h);
    (x(c.x), y(c.y), x(c.r()), y(c.b()))
}
/// How much changed in a part from `a` to `b`, of white, where all of it went by `d` pixels.
fn change(a: &Gray, b: &Gray, part: &Box2, d: [i64; 2]) -> f32 {
    let (x0, y0, x1, y1) = pixels(a, part);
    // what was there before and behind stays inside of the picture
    let (x0, x1) = ((x0 as i64).max(-d[0]).max(0), (x1 as i64).min(a.w as i64 - d[0]).min(a.w as i64));
    let (y0, y1) = ((y0 as i64).max(-d[1]).max(0), (y1 as i64).min(a.h as i64 - d[1]).min(a.h as i64));
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let (mut s, mut n) = (0u64, 0u64);
    for y in y0..y1 {
        let p = &a.row(y as usize)[x0 as usize..x1 as usize];
        let q = &b.row((y + d[1]) as usize)[(x0 + d[0]) as usize..(x1 + d[0]) as usize];
        for (p, q) in p.iter().zip(q) {
            // (noise is no movement)
            let d = p.abs_diff(*q) as u64;
            s += if d > 1300 { d } else { 0 };
            n += 1;
        }
    }
    s as f32 / n.max(1) as f32 / 65535.0
}
/// How the slate went from one picture to the next: a hand trembles.
fn went(a: &Gray, b: &Gray, slate: &Box2) -> [i64; 2] {
    const FAR: i64 = 4;
    (-FAR..=FAR)
        .flat_map(|y| (-FAR..=FAR).map(move |x| [x, y]))
        .map(|d| (change(a, b, slate, d) + 1e-5 * (d[0].abs() + d[1].abs()) as f32, d))
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map_or([0, 0], |x| x.1)
}
fn patch(g: &Gray, b: &Box2) -> Vec<f32> {
    let cell = |x: usize, y: usize| {
        let (w, h) = (b.w / PATCH.0 as f32, b.h / PATCH.1 as f32);
        let (x0, y0, x1, y1) = pixels(g, &Box2::new(b.x + x as f32 * w, b.y + y as f32 * h, w, h));
        let s: u64 = (y0..y1).map(|y| g.row(y)[x0..x1].iter().map(|v| *v as u64).sum::<u64>()).sum();
        s as f32 / ((x1 - x0) * (y1 - y0)).max(1) as f32 / 65535.0
    };
    let mut v: Vec<f32> = (0..PATCH.1).flat_map(|y| (0..PATCH.0).map(move |x| (x, y))).map(|(x, y)| cell(x, y)).collect();
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    v.iter_mut().for_each(|x| *x -= mean);
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    v.iter_mut().for_each(|x| *x /= len);
    v
}
/// The clap of a slate that was read, in frames `from..=to`.
pub fn find(src: &Arc<dyn VideoSource>, slate: &Slate, from: i64, to: i64, ctl: &Ctl) -> Result<Option<Clap>> {
    let b = slate.bounds.clamped();
    if b.w <= 0.0 || b.h <= 0.0 || to - from < 4 {
        return Ok(None);
    }
    let mut v: Vec<Seen> = vec![];
    let mut last: Option<Arc<crate::image::Pyramid>> = None;
    let mut where_ = None;
    read(src, Order::new(from, to), &Want::luma(SIZE, 1), ctl, |f| {
        let p = f.luma.context("no picture")?;
        let g = &p.levels[0];
        // open sticks reach over the slate by half of its width
        let sticks = *where_.get_or_insert_with(|| {
            let up = 0.6 * b.w * g.w as f32 / g.h.max(1) as f32;
            let top = (b.y - up).max(0.0);
            Box2::new(b.x - 0.1 * b.w, top, 1.2 * b.w, (b.y - top).max(0.01)).clamped()
        });
        let (a, s) = last.as_ref().map_or((0.0, 0.0), |l| {
            let d = went(&l.levels[0], g, &b);
            (change(&l.levels[0], g, &sticks, d), change(&l.levels[0], g, &b, d))
        });
        v.push(Seen { frame: f.index, sticks: a, slate: s, patch: patch(g, &b) });
        last = Some(p);
        Ok(true)
    })?;
    let Some(read_at) = v.iter().min_by_key(|s| (s.frame - slate.frame).abs()) else { return Ok(None) };
    let known = read_at.patch.clone();
    let there = |s: &Seen| s.patch.iter().zip(&known).map(|(a, b)| a * b).sum::<f32>() >= THERE;
    // what they moved into this frame, and stand still behind it
    let stop = |i: usize| {
        let s = &v[i];
        if i + 2 >= v.len() || !there(s) || !there(&v[i + 1]) || s.sticks < MORE * s.slate.max(0.5 * MOVES) {
            return 0.0;
        }
        s.sticks - 2.0 * v[i + 1].sticks.max(v[i + 2].sticks)
    };
    let all: Vec<f32> = (0..v.len()).map(stop).collect();
    let most = all.iter().copied().fold(0.0, f32::max);
    if most < MOVES {
        return Ok(None);
    }
    let i = all.iter().rposition(|s| *s >= 0.4 * most).unwrap_or(0);
    let others = all.iter().enumerate().filter(|(k, s)| k.abs_diff(i) > 2 && **s >= 0.8 * most).count();
    let confidence = (all[i] / (4.0 * MOVES)).clamp(0.3, 1.0) / (1.0 + 0.5 * others as f32);
    Ok(Some(Clap { frame: v[i].frame, confidence }))
}
