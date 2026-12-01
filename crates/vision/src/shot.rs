//! What kind of shot it is: how close the subject is, and what the camera does.
use crate::apple::Face;
use crate::camera::CameraPath;
use crate::geom::*;
use crate::path::{gaussian, running_median};
use crate::quality::shake;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotSize {
    ExtremeWide,
    Wide,
    MediumWide,
    Medium,
    MediumClose,
    Close,
    ExtremeClose,
}
/// Height of the visible person in head heights: what a shot size means.
fn by_face(height: f32) -> ShotSize {
    // Vision's face box spans about two thirds of a head
    match height * 1.5 {
        h if h >= 0.95 => ShotSize::ExtremeClose,
        h if h >= 0.48 => ShotSize::Close,
        h if h >= 0.30 => ShotSize::MediumClose,
        h if h >= 0.18 => ShotSize::Medium,
        h if h >= 0.125 => ShotSize::MediumWide,
        h if h >= 0.05 => ShotSize::Wide,
        _ => ShotSize::ExtremeWide,
    }
}
/// Shot size of one picture from the largest face, else the largest whole person; None without people. `people`: boxes of whole people.
pub fn shot_size(faces: &[Face], people: &[Box2]) -> Option<(ShotSize, f32)> {
    if let Some(f) = faces.iter().max_by(|a, b| a.bounds.h.total_cmp(&b.bounds.h)) {
        return Some((by_face(f.bounds.h), f.confidence));
    }
    let p = people.iter().max_by(|a, b| a.h.total_cmp(&b.h))?;
    // a whole person is about seven and a half heads; one cut off by the frame is at least as close
    let size = match p.h {
        h if h >= 0.85 && p.b() > 0.97 => ShotSize::Medium,
        h if h >= 0.75 => ShotSize::MediumWide,
        h if h >= 0.30 => ShotSize::Wide,
        _ => ShotSize::ExtremeWide,
    };
    Some((size, 0.5))
}
/// Shot size of a shot: the middle of what its samples say, weighted by confidence. None when hardly any sample shows people.
pub fn typical_size(samples: &[Option<(ShotSize, f32)>]) -> Option<ShotSize> {
    let mut v: Vec<(ShotSize, f32)> = samples.iter().flatten().copied().collect();
    if v.is_empty() || v.len() * 4 < samples.len() {
        return None;
    }
    v.sort_by_key(|a| a.0);
    let half = v.iter().map(|x| x.1).sum::<f32>() * 0.5;
    let mut sum = 0.0;
    v.iter()
        .find(|x| {
            sum += x.1;
            sum >= half
        })
        .map(|x| x.0)
}

// ------------------------------------------------------------------ camera
/// Directions are those of the camera, not of the picture.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Move {
    Static,
    Handheld,
    PanLeft,
    PanRight,
    TiltUp,
    TiltDown,
    ZoomIn,
    ZoomOut,
    /// The camera itself travels (dolly, gimbal, drone): near and far parts of the picture move differently.
    PushIn,
    PullOut,
    TruckLeft,
    TruckRight,
    Rise,
    Sink,
    Roll,
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveSpan {
    pub first: i64,
    pub last: i64,
    pub kind: Move,
    /// Picture heights per second, or (zoom, push) natural logarithm of the size per second, or (roll) degrees per second.
    pub speed: f32,
    /// Pixels of a 1080-line picture.
    pub shake: f32,
    /// 0..1
    pub confidence: f32,
}
/// Speeds below these are standing still: picture heights, logarithm of the size, radians; per second.
const LATERAL: f64 = 0.05;
const SCALE: f64 = 0.03;
const TURN: f64 = 0.03;
/// Share of the motion by which near and far parts must differ for the camera to be travelling.
const TRAVEL: f32 = 0.09;
/// Shake of a tripod stays below this, pixels of a 1080-line picture.
const CALM: f32 = 0.9;

/// What the camera does over time; spans of the same kind are joined, spans shorter than half a second are given to their neighbours.
pub fn camera_moves(path: &CameraPath, fps: f64) -> Vec<MoveSpan> {
    let jolt = shake(path, fps);
    let k = gaussian((fps * 0.08).max(1.0));
    let r = k.len() as i64 / 2;
    let mut out: Vec<MoveSpan> = vec![];
    for (a, b) in path.shots() {
        if b - a < 2 {
            out.push(MoveSpan {
                first: path.first + a as i64,
                last: path.first + b as i64 - 1,
                kind: Move::Static,
                speed: 0.0,
                shake: 0.0,
                confidence: 0.0,
            });
            continue;
        }
        let v: Vec<[f64; 4]> = (a..b)
            .map(|i| {
                // the first frame repeats its successor: the motion into it belongs to another shot
                let p = Pose::from_matrix(&path.motion[i.max(a + 1)].m, [0.0; 2]).unwrap_or_default();
                [p.pos[0] * fps, p.pos[1] * fps, p.scale.ln() * fps, p.rotation * fps]
            })
            .collect();
        let n = v.len() as i64;
        // shake out, sudden starts and stops kept
        let w = (fps * 0.4).round().max(2.0) as usize;
        let med: Vec<Vec<f64>> = (0..4).map(|c| running_median(&v.iter().map(|x| x[c]).collect::<Vec<_>>(), w)).collect();
        let smooth: Vec<[f64; 4]> = (0..n)
            .map(|i| {
                let (mut s, mut total) = ([0.0; 4], 0.0);
                for (j, c) in k.iter().enumerate() {
                    let q = i + j as i64 - r;
                    if (0..n).contains(&q) {
                        (0..4).for_each(|x| s[x] += c * med[x][q as usize]);
                        total += c;
                    }
                }
                s.map(|x| x / total)
            })
            .collect();
        // depth is measured over short stretches: the typical value around a frame
        let depth: Vec<Option<f32>> = (0..n)
            .map(|i| {
                let w = (fps * 1.5) as i64;
                let mut d: Vec<f32> = ((i - w).max(0)..(i + w + 1).min(n)).filter_map(|q| path.motion[a + q as usize].depth).collect();
                let m = d.len() / 2;
                (d.len() >= 4).then(|| *d.select_nth_unstable_by(m, f32::total_cmp).1)
            })
            .collect();
        let kinds: Vec<(Move, f64, f32)> = (0..n as usize)
            .map(|i| {
                let [x, y, z, t] = smooth[i];
                // each motion in units of its own threshold, where it would move the picture about equally
                let (lx, ly, lz, lt) = (x.abs() / LATERAL, y.abs() / LATERAL, z.abs() / SCALE, t.abs() / TURN);
                let top = lx.max(ly).max(lz).max(lt);
                let travel = depth[i].is_some_and(|d| d > TRAVEL);
                let sure = |d: f32| ((top - 1.0) / 2.0).clamp(0.0, 1.0) as f32 * d;
                let how = depth[i].map(|d| ((d - TRAVEL).abs() / TRAVEL).clamp(0.3, 1.0)).unwrap_or(0.5);
                if top < 1.0 {
                    let j = jolt[a + i];
                    return if j > CALM {
                        (Move::Handheld, 0.0, ((j - CALM) / CALM).clamp(0.3, 1.0))
                    } else {
                        (Move::Static, 0.0, ((CALM - j) / CALM).clamp(0.3, 1.0))
                    };
                }
                if lz >= top * 0.75 {
                    let kind = match (z > 0.0, travel) {
                        (true, false) => Move::ZoomIn,
                        (false, false) => Move::ZoomOut,
                        (true, true) => Move::PushIn,
                        (false, true) => Move::PullOut,
                    };
                    return (kind, z.abs(), sure(how));
                }
                if lt == top {
                    return (Move::Roll, t.abs().to_degrees(), sure(0.8));
                }
                // the picture moves against the camera
                let kind = match (lx >= ly, x < 0.0, y < 0.0, travel) {
                    (true, true, _, false) => Move::PanRight,
                    (true, false, _, false) => Move::PanLeft,
                    (true, true, _, true) => Move::TruckRight,
                    (true, false, _, true) => Move::TruckLeft,
                    (false, _, true, false) => Move::TiltDown,
                    (false, _, false, false) => Move::TiltUp,
                    (false, _, true, true) => Move::Sink,
                    (false, _, false, true) => Move::Rise,
                };
                (kind, x.hypot(y), sure(how))
            })
            .collect();
        // runs, then short runs joined to the longer neighbour
        let mut runs: Vec<(usize, usize)> = vec![];
        for i in 0..kinds.len() {
            match runs.last_mut() {
                Some(l) if kinds[l.0].0 == kinds[i].0 => l.1 = i,
                _ => runs.push((i, i)),
            }
        }
        let least = (fps * 0.5) as usize;
        let mut labels: Vec<Move> = kinds.iter().map(|k| k.0).collect();
        while runs.len() > 1 {
            let Some(s) = (0..runs.len()).filter(|s| runs[*s].1 - runs[*s].0 < least).min_by_key(|s| (runs[*s].1 - runs[*s].0, *s)) else {
                break;
            };
            let len = |s: usize| runs[s].1 - runs[s].0;
            let into = if s == 0 {
                1
            } else if s + 1 == runs.len() || len(s - 1) >= len(s + 1) {
                s - 1
            } else {
                s + 1
            };
            let kind = labels[runs[into].0];
            labels[runs[s].0..=runs[s].1].fill(kind);
            runs.clear();
            for i in 0..labels.len() {
                match runs.last_mut() {
                    Some(l) if labels[l.0] == labels[i] => l.1 = i,
                    _ => runs.push((i, i)),
                }
            }
        }
        for (s, e) in runs {
            let own: Vec<&(Move, f64, f32)> = kinds[s..=e].iter().filter(|k| k.0 == labels[s]).collect();
            let m = own.len().max(1) as f64;
            let len = (e - s + 1) as f32;
            out.push(MoveSpan {
                first: path.first + (a + s) as i64,
                last: path.first + (a + e) as i64,
                kind: labels[s],
                speed: (own.iter().map(|k| k.1).sum::<f64>() / m) as f32,
                shake: jolt[a + s..=a + e].iter().sum::<f32>() / len,
                confidence: own.iter().map(|k| k.2).sum::<f32>() / len,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraOptions, CameraTracker};
    use crate::image::Pyramid;
    use crate::synth::{Layer, Scene, Texture};
    use std::sync::Arc;
    fn face(h: f32) -> Face {
        Face { bounds: Box2::centered([0.5, 0.4], h * 0.6, h), confidence: 0.9, ..Default::default() }
    }
    #[test]
    fn sizes() {
        let of = |h: f32| shot_size(&[face(h), face(h * 0.3)], &[]).unwrap().0;
        assert_eq!(
            [0.75, 0.4, 0.25, 0.15, 0.09, 0.05, 0.02].map(of),
            [
                ShotSize::ExtremeClose,
                ShotSize::Close,
                ShotSize::MediumClose,
                ShotSize::Medium,
                ShotSize::MediumWide,
                ShotSize::Wide,
                ShotSize::ExtremeWide
            ]
        );
        assert_eq!(shot_size(&[], &[Box2::new(0.4, 0.2, 0.1, 0.5)]).unwrap().0, ShotSize::Wide);
        assert!(shot_size(&[], &[]).is_none());
        let s = [Some((ShotSize::Close, 0.9)), Some((ShotSize::Close, 0.8)), Some((ShotSize::Wide, 0.3)), None];
        assert_eq!(typical_size(&s), Some(ShotSize::Close));
        assert_eq!(typical_size(&[None, None, None, None, None, Some((ShotSize::Close, 0.9))]), None);
    }
    /// Camera moves of a rendered sequence; the second layer is nearer and moves `near` times as much.
    fn classify(
        motion: impl Fn(f64) -> Mat3 + Send + Sync + Clone + 'static,
        near: Option<Arc<dyn Fn(f64) -> Mat3 + Send + Sync>>,
    ) -> (Move, f32, Vec<MoveSpan>) {
        let (far, front) = (Texture::new(91), Texture::new(92));
        let mut layers = vec![Layer::new(&far, motion)];
        if let Some(n) = near {
            // a fence of near things over a third of the picture
            for x in 0..3 {
                let n = n.clone();
                let px = 90.0 + 230.0 * x as f64;
                layers.insert(
                    0,
                    Layer::new(&front, move |t| n(t)).shaped(vec![[px, 40.0], [px + 85.0, 40.0], [px + 85.0, 330.0], [px, 330.0]]),
                );
            }
        }
        let s = Scene::new(640, 360, layers).noise(0.004);
        let mut t = CameraTracker::new(
            0,
            Arc::new(Pyramid::build(s.frame(0.0), 5)),
            CameraOptions { size: 640, features: 220, depth: true, ..Default::default() },
        );
        for i in 1..50 {
            t.step(Arc::new(Pyramid::build(s.frame(i as f64), 5)));
        }
        let v = camera_moves(&t.finish(), 25.0);
        let m = v.iter().max_by_key(|s| s.last - s.first).unwrap();
        (m.kind, m.shake, v)
    }
    const C: P2 = [320.0, 180.0];
    #[test]
    fn tripod_pans_tilts_and_zooms() {
        assert_eq!(classify(|_| Mat3::ID, None).0, Move::Static);
        assert_eq!(classify(|t| translation([-2.0 * t, 0.0]), None).0, Move::PanRight);
        assert_eq!(classify(|t| translation([2.0 * t, 0.1 * t]), None).0, Move::PanLeft);
        assert_eq!(classify(|t| translation([0.0, 1.5 * t]), None).0, Move::TiltUp);
        assert_eq!(classify(|t| translation([0.0, -1.5 * t]), None).0, Move::TiltDown);
        assert_eq!(classify(|t| about(C, 1.004f64.powf(t), 0.0, [0.0; 2]), None).0, Move::ZoomIn);
        assert_eq!(classify(|t| about(C, 1.004f64.powf(-t), 0.0, [0.0; 2]), None).0, Move::ZoomOut);
        assert_eq!(classify(|t| about(C, 1.0, 0.003 * t, [0.0; 2]), None).0, Move::Roll);
    }
    #[test]
    fn hand_held_and_travelling_cameras() {
        let (x, y) = (crate::synth::shake(3, 0.06, 0.25), crate::synth::shake(4, 0.06, 0.25));
        let (kind, px, _) = classify(move |t| translation([1.6 * x(t), 1.4 * y(t)]), None);
        assert!(kind == Move::Handheld && px > 1.0, "{kind:?} {px}");
        // zooming moves near and far alike, pushing in does not
        let zoom = |t: f64| about(C, 1.004f64.powf(t), 0.0, [0.0; 2]);
        assert_eq!(classify(zoom, Some(Arc::new(zoom))).0, Move::ZoomIn);
        let push = classify(zoom, Some(Arc::new(|t| about(C, 1.009f64.powf(t), 0.0, [0.0; 2]))));
        assert_eq!(push.0, Move::PushIn, "{:?}", push.2);
        let pan = |t: f64| translation([-1.5 * t, 0.0]);
        assert_eq!(classify(pan, Some(Arc::new(pan))).0, Move::PanRight);
        let truck = classify(pan, Some(Arc::new(|t| translation([-2.4 * t, 0.0]))));
        assert_eq!(truck.0, Move::TruckRight, "{:?}", truck.2);
    }
    #[test]
    fn a_shot_can_hold_several_moves() {
        let f = |t: f64| translation([if t < 24.0 { 0.0 } else { -2.5 * (t - 24.0) }, 0.0]);
        let v = classify(f, None).2;
        assert_eq!(v.iter().map(|s| s.kind).collect::<Vec<_>>(), vec![Move::Static, Move::PanRight], "{v:?}");
        assert!((v[0].last - 24).abs() <= 7 && v[1].last == 49 && v[0].last + 1 == v[1].first, "{v:?}");
    }
}
