//! Whether the mouth in a picture moves: how far it is open in every frame that is looked at, by the landmarks of the one face that is there. A picture
//! without a face, with several, or with one that is turned away says nothing about who speaks, and that is told.
use crate::apple::{self, Face};
use crate::frames::{Ctl, Order, Picture, View, Want, read};
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

/// Longest side of the pictures that are looked at.
const SIDE: u32 = 960;
/// A face below this confidence is none; one of less than this share of the largest one's height is in the background.
const SURE: f32 = 0.5;
const SMALL: f32 = 0.4;
/// Seconds on both sides of a moment that are looked at together.
pub const WINDOW: f64 = 0.45;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Seen {
    Nobody,
    Several,
    /// Turned away, or too small to tell.
    Unclear,
    /// How far its mouth is open, in distances between its eyes.
    One(f32),
}
fn middle(p: &[[f32; 2]]) -> Option<[f32; 2]> {
    let n = p.len() as f32;
    (n > 0.0).then(|| [p.iter().map(|q| q[0]).sum::<f32>() / n, p.iter().map(|q| q[1]).sum::<f32>() / n])
}
/// How far a mouth is open: the height of the inside of the lips across the line of the eyes, in distances between the eyes. None: it cannot be told.
pub fn opening(p: &Picture, f: &Face) -> Option<f32> {
    let l = f.landmarks.as_ref()?;
    let px = |q: [f32; 2]| [q[0] * p.w as f32, q[1] * p.h as f32];
    let (a, b) = (px(middle(&l.left_eye)?), px(middle(&l.right_eye)?));
    let (a, b) = if a[0] < b[0] { (a, b) } else { (b, a) };
    let e = (b[0] - a[0]).hypot(b[1] - a[1]);
    if e < 12.0 || f.yaw.abs() > 0.6 || l.inner_lips.len() < 4 {
        return None;
    }
    let (cs, sn) = ((b[0] - a[0]) / e, (b[1] - a[1]) / e);
    let down = |q: &[f32; 2]| {
        let q = px(*q);
        -q[0] * sn + q[1] * cs
    };
    let (lo, hi) = l.inner_lips.iter().map(down).fold((f32::MAX, f32::MIN), |m, v| (m.0.min(v), m.1.max(v)));
    Some((hi - lo) / e)
}
/// What a picture shows.
pub fn look(p: &Picture) -> Result<Seen> {
    let mut v: Vec<Face> = apple::faces(p, true, false)?.into_iter().filter(|f| f.confidence >= SURE).collect();
    let tall = v.iter().map(|f| f.bounds.h).fold(0.0, f32::max);
    v.retain(|f| f.bounds.h >= tall * SMALL);
    Ok(match &v[..] {
        [] => Seen::Nobody,
        [f] => opening(p, f).map_or(Seen::Unclear, Seen::One),
        _ => Seen::Several,
    })
}
/// The frames `from..=to` of a recording, every `step`th: (frame, what it shows).
pub fn lips(src: &Arc<dyn VideoSource>, from: i64, to: i64, step: u32, view: View, ctl: &Ctl) -> Result<Vec<(i64, Seen)>> {
    let mut out = vec![];
    read(src, Order::new(from, to).every(step), &Want::picture(SIDE, view), ctl, |f| {
        out.push((f.index, look(&f.picture.context("no picture")?)?));
        Ok(true)
    })?;
    Ok(out)
}
/// How much the mouth moves around a moment: how far its opening is from its mean there. `seen`: (seconds, what is shown), by time. None: it cannot be
/// told (too few of the pictures there show one face).
pub fn motion(seen: &[(f64, Seen)], at: f64) -> Option<f32> {
    let a = seen.partition_point(|x| x.0 < at - WINDOW);
    let b = seen.partition_point(|x| x.0 <= at + WINDOW);
    let v: Vec<f32> = seen[a..b].iter().filter_map(|x| if let Seen::One(o) = x.1 { Some(o) } else { None }).collect();
    if v.len() < 4 || v.len() * 3 < (b - a) * 2 {
        return None;
    }
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    Some((v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apple::Landmarks;
    /// An upright face whose eyes are 100 px apart, the inside of its lips `open` px high; turned by `roll`.
    fn face(open: f32, roll: f32) -> (Picture, Face) {
        let p = Picture { w: 400, h: 300, bgra: vec![0; 400 * 300 * 4] };
        let turn = |x: f32, y: f32| {
            let (s, c) = roll.sin_cos();
            [(200.0 + x * c - y * s) / 400.0, (150.0 + x * s + y * c) / 300.0]
        };
        let l = Landmarks {
            left_eye: vec![turn(-50.0, 0.0)],
            right_eye: vec![turn(50.0, 0.0)],
            inner_lips: vec![turn(-20.0, 80.0), turn(0.0, 80.0 - open / 2.0), turn(20.0, 80.0), turn(0.0, 80.0 + open / 2.0)],
            ..Default::default()
        };
        (p, Face { landmarks: Some(l), confidence: 1.0, ..Default::default() })
    }
    #[test]
    fn an_opening_is_measured_across_the_eyes() {
        for roll in [0.0, 0.4, -0.3] {
            for open in [4.0, 20.0, 45.0] {
                let (p, f) = face(open, roll);
                assert!((opening(&p, &f).unwrap() - open / 100.0).abs() < 1e-3, "{open} {roll}");
            }
        }
        let (p, mut f) = face(10.0, 0.0);
        f.yaw = 0.8;
        assert_eq!(opening(&p, &f), None, "turned away");
        f.landmarks = None;
        assert_eq!(opening(&p, &f), None);
    }
    #[test]
    fn a_moving_mouth_moves() {
        let at = |i: usize| i as f64 * 0.1;
        let of = |f: &dyn Fn(usize) -> Seen| -> Vec<(f64, Seen)> { (0..40).map(|i| (at(i), f(i))).collect() };
        let talks = of(&|i| Seen::One(0.2 + 0.12 * (i as f32 * 1.9).sin()));
        let still = of(&|i| Seen::One(0.05 + 0.004 * (i as f32 * 2.7).sin()));
        assert!(motion(&talks, 2.0).unwrap() > 0.06 && motion(&still, 2.0).unwrap() < 0.005);
        // an open mouth that stays open does not speak
        assert!(motion(&of(&|_| Seen::One(0.4)), 2.0).unwrap() < 1e-6);
        assert_eq!(motion(&of(&|i| if i % 2 == 0 { Seen::One(0.2) } else { Seen::Several }), 2.0), None);
        assert_eq!(motion(&of(&|_| Seen::Nobody), 2.0), None);
        assert_eq!(motion(&[], 0.0), None);
    }
}
