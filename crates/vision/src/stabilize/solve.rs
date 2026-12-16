//! The virtual camera of one shot: how the crop has to move in every frame so that the result looks as if shot from a tripod, a dolly or a fluid head.
use super::{CORNERS, Held, Method, Settings};
use crate::gyro::{self, Gyro};
use crate::camera::*;
use crate::geom::*;
use crate::path::*;
use pn_base::*;
use rayon::prelude::*;

/// Corrections smaller than this are not worth a pixel: border kept free of interpolation, picture heights.
const MARGIN: f64 = 0.0008;

/// How much larger or smaller than it was shot the picture may be made to keep its size steady.
const BREATH: f64 = 0.02;

/// How far the roll of the steadied picture may be from the slow roll of the camera: 0.05 degrees. Anything from 0.02 to 0.1 works alike.
const LEAN: f64 = 0.0009;
/// What bending the slow roll costs, at 30 frames a second: the middle of 9 to 11. Measured on hand-held walks and strong shake, with and without a
/// roll of 10 degrees in 8 s, eight of each (`the_horizon_stays_level_…`): below 9 strong shake leans by more than half a degree (8: 0.52, 10: 0.48,
/// 12: 0.46), above 11 a roll that is eased within 4 s is carried too far (8: 111 %, 10: 114 %, 12: 116 %, 16: 122 %).
const BEND: f64 = 10.0;

/// x' = [[a, -b], [b, a]] x + t
type Sim = [f64; 4];
fn sim_of(m: &Mat3, model: Model) -> Sim {
    let p = Pose::from_matrix(m, [0.0; 2]).unwrap_or_default();
    match model {
        Model::Translation => [1.0, 0.0, p.pos[0], p.pos[1]],
        _ => [p.scale * p.rotation.cos(), p.scale * p.rotation.sin(), p.pos[0], p.pos[1]],
    }
}
fn mat_of(s: Sim) -> Mat3 {
    similarity(s[0], s[1], [s[2], s[3]])
}
/// The virtual camera of frames `a..b`, and what of it the crop of `s.max_zoom` did not hold.
pub(super) fn solve_shot(path: &CameraPath, gyro: Option<&Gyro>, a: usize, b: usize, s: &Settings, fps: f64) -> Result<(Vec<Mat3>, Held)> {
    let n = b - a;
    if n < 3 {
        return Ok((vec![Mat3::ID; n], Held::default()));
    }
    // motion[i] belongs to frame a + i; the first one comes from another shot
    let motion: Vec<Sim> = (0..n).map(|i| if i == 0 { [1.0, 0.0, 0.0, 0.0] } else { sim_of(&path.motion[a + i].m, s.model) }).collect();
    let fixed = match (s.lock, gyro) {
        (false, _) => None,
        (true, None) => locked(&motion, path.aspect, s),
        (true, Some(g)) => held(g, a, b, path.aspect, s),
    };
    let (sims, held) = match (fixed, s.method) {
        (Some(f), _) => (f, Held::default()),
        (None, Method::Cinematic) => {
            (cinematic(&motion, path.aspect, s, if s.lock { Smoothness::LOCKED } else { Smoothness::CINEMATIC }, fps)?, Held::default())
        }
        (None, Method::Gaussian { .. }) if s.lock => (cinematic(&motion, path.aspect, s, Smoothness::LOCKED, fps)?, Held::default()),
        (None, Method::Gaussian { seconds }) => gaussian_path(&motion, path.aspect, s, seconds * fps),
    };
    if let Some(g) = gyro {
        return Ok((sims.iter().enumerate().map(|(i, c)| turned(g, a + i, c)).collect(), held));
    }
    let mut pull: Vec<Mat3> = sims.into_iter().map(mat_of).collect();
    if s.model == Model::Perspective {
        remove_wobble(path, a, &mut pull, fps);
    }
    Ok((pull, held))
}
/// A shift and a roll of the crop as the turn of a camera that does the same to the middle of its picture.
fn turned(g: &Gyro, i: usize, c: &Sim) -> Mat3 {
    let f = g.focal[i] as f64;
    let d = gyro::ray(g.lens.as_ref(), [c[2] / f, c[3] / f]);
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    // from straight ahead to there, about an axis in the picture
    let (s, a) = (d[0].hypot(d[1]), (d[2] / n).clamp(-1.0, 1.0).acos());
    let lean = if s > 1e-12 { gyro::turn([-d[1] / s * a, d[0] / s * a, 0.0]) } else { [1.0, 0.0, 0.0, 0.0] };
    let roll = gyro::turn([0.0, 0.0, c[1].atan2(c[0])]);
    gyro::seen(&gyro::matrix(gyro::times(lean, roll)), f, f)
}
/// The same for a camera whose turns were recorded: it looks the way it looked on the whole, when the crop allows it.
fn held(g: &Gyro, a: usize, b: usize, aspect: f64, s: &Settings) -> Option<Vec<Sim>> {
    let q = |i: usize| g.turns[i].map(|v| v as f64);
    let mut mean = [0.0; 4];
    for i in a..b {
        let x = q(i);
        let k = if x.iter().zip(q(a)).map(|(x, y)| x * y).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
        (0..4).for_each(|c| mean[c] += x[c] * k);
    }
    let n = mean.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n < 1e-9 {
        return None;
    }
    let mean = mean.map(|v| v / n);
    let out: Option<Vec<Sim>> = (a..b)
        .map(|i| {
            let (m, f) = (gyro::matrix(gyro::times(q(i), gyro::back(mean))), g.focal[i] as f64);
            let p = gyro::point(g.lens.as_ref(), m.apply([0.0, 0.0, 1.0]))?;
            // what is left when the lean is taken back is the roll
            let lean = turned(g, i, &[1.0, 0.0, p[0] * f, p[1] * f]);
            let roll = gyro::axis_of(&gyro::unseen(&lean, f).inverse().mul(&m))[2];
            Some([roll.cos(), roll.sin(), p[0] * f, p[1] * f])
        })
        .collect();
    out.filter(|o| o.iter().all(|b| room(b, aspect, s.max_zoom) >= 1.0))
}
/// A camera that does not move at all, when the crop allows it.
fn locked(motion: &[Sim], aspect: f64, s: &Settings) -> Option<Vec<Sim>> {
    let mut c = Mat3::ID;
    let all: Vec<Mat3> = motion
        .iter()
        .map(|m| {
            c = compose(&mat_of(*m), &c);
            c
        })
        .collect();
    // the mean position, as seen from the first frame
    let mean = all.iter().fold([0.0; 4], |acc, c| {
        let q = sim_of(&inverse(c), Model::Similarity);
        std::array::from_fn(|k| acc[k] + q[k] / all.len() as f64)
    });
    let out: Vec<Sim> = all.iter().map(|c| sim_of(&compose(c, &mat_of(mean)), s.model)).collect();
    // a camera that moves in, or zooms, has no place of its own to stand still at
    let steady = |b: &Sim| (b[0].hypot(b[1]) - 1.0).abs() <= 2.5 * BREATH;
    out.iter().all(|b| steady(b) && room(b, aspect, s.max_zoom) >= 1.0).then_some(out)
}
/// How far from the identity towards `b` the crop stays inside the picture: >= 1 = all the way.
fn room(b: &Sim, aspect: f64, zoom: f64) -> f64 {
    let half = [aspect * 0.5, 0.5];
    let mut k = f64::MAX;
    for c in CORNERS {
        let p = [c[0] * half[0] / zoom, c[1] * half[1] / zoom];
        let q = [b[0] * p[0] - b[1] * p[1] + b[2], b[1] * p[0] + b[0] * p[1] + b[3]];
        for axis in 0..2 {
            let d = q[axis] - p[axis];
            let limit = half[axis] - MARGIN;
            if d > 0.0 {
                k = k.min((limit - p[axis]) / d);
            } else if d < 0.0 {
                k = k.min((-limit - p[axis]) / d);
            }
        }
    }
    k
}
/// Rotation (radians) that takes every frame from the roll it was shot with to the slow roll of the camera, as far as the crop has room for it. A path
/// that wants to change little flattens a roll that was meant, and leans where it stands still; a weight against that keeps either the one or the other
/// straight, a corridor keeps both.
fn levels(motion: &[Sim], aspect: f64, s: &Settings, fps: f64) -> Result<Vec<f64>> {
    let mut sum = 0.0;
    let roll: Vec<f64> = motion
        .iter()
        .map(|m| {
            sum += m[1].atan2(m[0]);
            sum
        })
        .collect();
    // straight lines with a few soft bends, of any slope
    let k = fps / 30.0;
    let bends = Smoothness { still: 0.0, even: BEND * k * k, eased: BEND * k * k * k };
    let (lo, hi): (Vec<f64>, Vec<f64>) = roll.iter().map(|r| (r - 4.0, r + 4.0)).unzip();
    let slow = corridor(&lo, &hi, &roll, 1.0, bends, 1e-4)?;
    let off: Vec<f64> = roll.iter().zip(&slow).map(|(r, s)| r - s).collect();
    // one share for the whole shot: one that changed from frame to frame would roll the picture by itself, slower than shake
    let k = off.iter().map(|a| (room(&[1.0, *a, 0.0, 0.0], aspect, s.max_zoom) * 0.9).clamp(0.0, 1.0)).fold(1.0, f64::min);
    Ok(off.iter().map(|a| (a * k).clamp(-0.28, 0.28)).collect())
}
/// L1-optimal virtual camera (Grundmann et al. 2011) on similarities: the crop of frame t moves by B_t in the picture of frame t, and the differences
/// of the resulting camera path are minimized while every corner of the crop stays inside the picture.
fn cinematic(motion: &[Sim], aspect: f64, s: &Settings, w: Smoothness, fps: f64) -> Result<Vec<Sim>> {
    let n = motion.len();
    // translation only needs two unknowns per frame
    let nv = if s.model == Model::Translation { 2 } else { 4 };
    let back: Vec<Sim> = motion.iter().map(|m| sim_of(&inverse(&mat_of(*m)), s.model)).collect();
    let level = levels(motion, aspect, s, fps)?;
    let mut p = Problem { n: n * nv, unit: 1.0 / 1080.0, ..Default::default() };
    // adds k * (G after B_frame)[component] to a row
    let add = |r: &mut Row, frame: usize, g: &Sim, comp: usize, k: f64| {
        let v = |c: usize| (frame * nv + c) as u32;
        if nv == 2 {
            r.terms.push((v(comp), k));
            r.constant += k * g[2 + comp];
            return;
        }
        match comp {
            0 => r.terms.extend([(v(0), k * g[0]), (v(1), -k * g[1])]),
            1 => r.terms.extend([(v(0), k * g[1]), (v(1), k * g[0])]),
            2 => {
                r.terms.extend([(v(2), k * g[0]), (v(3), -k * g[1])]);
                r.constant += k * g[2];
            }
            _ => {
                r.terms.extend([(v(2), k * g[1]), (v(3), k * g[0])]);
                r.constant += k * g[3];
            }
        }
    };
    const ID: Sim = [1.0, 0.0, 0.0, 0.0];
    for t in 0..n {
        for comp in 0..nv {
            if t + 1 < n {
                let mut r = Row::default();
                add(&mut r, t + 1, &back[t + 1], comp, 1.0);
                add(&mut r, t, &ID, comp, -1.0);
                p.smooth.push((r, w.still));
            }
            if t + 2 < n {
                let mut r = Row::default();
                add(&mut r, t + 2, &back[t + 2], comp, 1.0);
                add(&mut r, t + 1, &ID, comp, -1.0);
                add(&mut r, t + 1, &back[t + 1], comp, -1.0);
                add(&mut r, t, &ID, comp, 1.0);
                p.smooth.push((r, w.even));
            }
            if t + 3 < n {
                let mut r = Row::default();
                add(&mut r, t + 3, &back[t + 3], comp, 1.0);
                add(&mut r, t + 2, &ID, comp, -1.0);
                add(&mut r, t + 2, &back[t + 2], comp, -2.0);
                add(&mut r, t + 1, &ID, comp, 2.0);
                add(&mut r, t + 1, &back[t + 1], comp, 1.0);
                add(&mut r, t, &ID, comp, -1.0);
                p.smooth.push((r, w.eased));
            }
        }
        let half = [aspect * 0.5, 0.5];
        let v = |c: usize| t * nv + c;
        for c in if nv == 2 { &CORNERS[..1] } else { &CORNERS[..] } {
            let q = [c[0] * half[0] / s.max_zoom, c[1] * half[1] / s.max_zoom];
            for axis in 0..2 {
                let limit = half[axis] - MARGIN;
                let (row, lo, hi) = if nv == 2 {
                    // all four corners move together
                    let free = limit - half[axis] / s.max_zoom;
                    (Row::new(&[(v(axis), 1.0)]), -free, free)
                } else if axis == 0 {
                    (Row::new(&[(v(0), q[0]), (v(1), -q[1]), (v(2), 1.0)]), -limit, limit)
                } else {
                    (Row::new(&[(v(0), q[1]), (v(1), q[0]), (v(3), 1.0)]), -limit, limit)
                };
                p.bounds.push((row, lo, hi));
            }
        }
        if nv == 4 {
            // walking towards something, or a zoom, is what was meant: only its trembling goes, and the crop stays what was asked for
            p.bounds.push((Row::new(&[(v(0), 1.0)]), 1.0 - BREATH, 1.0 + BREATH));
            p.bounds.push((Row::new(&[(v(1), 1.0)]), level[t] - LEAN, level[t] + LEAN));
            p.pull.push((v(0), 1.0, 0.02));
        }
        for c in if nv == 2 { 0..2 } else { 1..4 } {
            p.pull.push((v(c), if nv == 4 && c == 1 { level[t] } else { 0.0 }, 0.02));
        }
    }
    let start: Vec<f64> = (0..n * nv)
        .map(|i| match (nv, i % nv) {
            (4, 0) => 1.0,
            (4, 1) => level[i / 4],
            _ => 0.0,
        })
        .collect();
    let x = solve(p, start)?;
    Ok(x.chunks(nv).map(|c| if nv == 2 { [1.0, 0.0, c[0], c[1]] } else { [c[0], c[1], c[2], c[3]] }).collect())
}
/// Each frame moves to where the local trend of its neighbours says it should be, as far as the crop allows. Where it does not allow all of it, the shift
/// follows the camera more there, smoothly; scale and roll are never cut back frame by frame (a share of them that changed from frame to frame would zoom
/// and roll the picture by itself, slower than shake: it breathes), but by one share for the whole shot where they alone do not fit.
fn gaussian_path(motion: &[Sim], aspect: f64, s: &Settings, sigma: f64) -> (Vec<Sim>, Held) {
    let n = motion.len();
    let mats: Vec<Mat3> = motion.iter().map(|m| mat_of(*m)).collect();
    let full: Vec<Sim> = (0..n)
        .into_par_iter()
        .map(|t| {
            let p = trend(&mats, t, sigma, |m| {
                let p = Pose::from_matrix(m, [0.0; 2]).unwrap_or_default();
                [p.pos[0], p.pos[1], p.scale.ln(), p.rotation]
            });
            let push = Pose { pos: [p[0], p[1]], scale: p[2].exp(), rotation: p[3], ..Default::default() }.matrix([0.0; 2]);
            sim_of(&inverse(&push), s.model)
        })
        .collect();
    let turns = full.iter().map(|b| room(&[b[0], b[1], 0.0, 0.0], aspect, s.max_zoom).clamp(0.0, 1.0)).fold(1.0, f64::min);
    let turned: Vec<Sim> = full.iter().map(|b| [1.0 + (b[0] - 1.0) * turns, b[1] * turns, b[2], b[3]]).collect();
    let shifted = |b: &Sim, k: f64| [b[0], b[1], b[2] * k, b[3] * k];
    let free: Vec<f64> = turned
        .par_iter()
        .map(|b| {
            if room(b, aspect, s.max_zoom) >= 1.0 {
                return 1.0;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..12 {
                let m = (lo + hi) * 0.5;
                if room(&shifted(b, m), aspect, s.max_zoom) >= 1.0 { lo = m } else { hi = m }
            }
            lo
        })
        .collect();
    let k = lower_envelope(&free, (sigma * 0.5).ceil().clamp(3.0, 60.0) as usize);
    let shifts = k.iter().cloned().fold(1.0, f64::min);
    (turned.iter().zip(&k).map(|(b, k)| shifted(b, *k)).collect(), Held { shifts, turns })
}
/// Value at k = 0 of the weighted line through `f(motion from frame t to frame t + k)`: an even move is left alone, also at the ends of a shot.
fn trend<const N: usize>(motion: &[Mat3], t: usize, sigma: f64, f: impl Fn(&Mat3) -> [f64; N]) -> [f64; N] {
    let r = (sigma * 3.0).ceil() as i64;
    let (mut s0, mut s1, mut s2) = (0.0, 0.0, 0.0);
    let (mut y0, mut y1) = ([0.0; N], [0.0; N]);
    let mut add = |k: i64, v: [f64; N]| {
        let x = k as f64;
        let w = (-0.5 * (x / sigma.max(1e-6)).powi(2)).exp();
        s0 += w;
        s1 += w * x;
        s2 += w * x * x;
        for c in 0..N {
            y0[c] += w * v[c];
            y1[c] += w * x * v[c];
        }
    };
    add(0, f(&Mat3::ID));
    let mut m = Mat3::ID;
    for k in 1..=r {
        let Some(x) = motion.get(t + k as usize) else { break };
        m = compose(x, &m);
        add(k, f(&m));
    }
    m = Mat3::ID;
    for k in 1..=r {
        // motion[0] leads into the shot from outside
        if t < k as usize {
            break;
        }
        m = compose(&inverse(&motion[t + 1 - k as usize]), &m);
        add(-k, f(&m));
    }
    let det = s0 * s2 - s1 * s1;
    std::array::from_fn(|c| if det.abs() < 1e-12 { y0[c] / s0 } else { (s2 * y0[c] - s1 * y1[c]) / det })
}
/// Shear and perspective that change faster than about half a second are taken out of the already steadied picture.
fn remove_wobble(path: &CameraPath, a: usize, pull: &mut [Mat3], fps: f64) {
    let n = pull.len();
    let steady: Vec<Mat3> = (0..n)
        .map(|i| if i == 0 { Mat3::ID } else { compose(&inverse(&pull[i]), &compose(&path.motion[a + i].m, &pull[i - 1])) })
        .collect();
    let warp: Vec<Mat3> = (0..n)
        .map(|t| {
            let p = trend(&steady, t, (fps * 0.4).max(2.0), |m| {
                let p = Pose::from_matrix(m, [0.0; 2]).unwrap_or_default();
                [p.shear[0], p.shear[1], p.persp[0], p.persp[1]]
            });
            Pose {
                shear: [p[0].clamp(-0.1, 0.1), p[1].clamp(-0.1, 0.1)],
                persp: [p[2].clamp(-0.2, 0.2), p[3].clamp(-0.2, 0.2)],
                ..Default::default()
            }
            .matrix([0.0; 2])
        })
        .collect();
    for (p, w) in pull.iter_mut().zip(&warp) {
        *p = compose(p, &inverse(w));
    }
}
