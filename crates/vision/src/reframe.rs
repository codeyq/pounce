//! Smart reframe: where to point a narrower (or wider) frame so that the subject stays in it, moved the way a camera operator would.
use crate::apple;
use crate::frames::*;
use crate::geom::*;
use crate::keys::{fit_keys, linear};
use crate::path::*;
use pn_base::*;
use pn_media::VideoSource;
use pn_model::schemas;
use pn_model::{Clip, Interp, Keyframe};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Face,
    Person,
    /// Chosen by the user or tracked.
    Object,
    /// Merely catches the eye.
    Salient,
}
/// Something worth keeping in the frame.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Interest {
    pub kind: Kind,
    pub bounds: Box2,
    /// 0..1
    pub weight: f32,
}
/// Interests of one sampled frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sighting {
    pub frame: i64,
    pub interests: Vec<Interest>,
}
/// Looks for subjects in every `step`-th frame of `from..=to`. `view` must be a display view.
pub fn sight(src: &Arc<dyn VideoSource>, from: i64, to: i64, step: u32, view: View, ctl: &Ctl) -> Result<Vec<Sighting>> {
    let mut out = vec![];
    read(src, Order::new(from, to).every(step), &Want::picture(1280, view), ctl, |f| {
        out.push(Sighting { frame: f.index, interests: look(&f.picture.context("no picture")?)? });
        Ok(true)
    })?;
    Ok(out)
}
/// Subjects of one picture.
pub fn look(p: &Picture) -> Result<Vec<Interest>> {
    let mut v: Vec<Interest> =
        apple::faces(p, false, false)?.iter().map(|f| Interest { kind: Kind::Face, bounds: f.bounds, weight: f.confidence }).collect();
    v.extend(apple::people(p, true)?.into_iter().map(|(b, c)| Interest { kind: Kind::Person, bounds: b, weight: c }));
    if v.is_empty() {
        let (heat, boxes) = apple::saliency(p)?;
        v.extend(boxes.into_iter().map(|(b, c)| Interest { kind: Kind::Salient, bounds: hot(&heat, b), weight: c }));
    }
    Ok(v)
}
/// What catches the eye inside of a box: the part of it around the hottest place that is at least half as hot. The boxes of the system reach from there
/// far into what nobody looks at (a disc at the left edge has one over three quarters of the picture), and their middle is not what they are about.
fn hot(m: &apple::RawMask, b: Box2) -> Box2 {
    let (w, h) = (m.w as usize, m.h as usize);
    let span = |a: f32, l: f32, n: usize| ((a * n as f32).floor().max(0.0) as usize).min(n)..(((a + l) * n as f32).ceil().max(0.0) as usize).min(n);
    let inside: Vec<usize> = span(b.y, b.h, h).flat_map(|y| span(b.x, b.w, w).map(move |x| y * w + x)).filter(|i| *i < m.v.len()).collect();
    let Some(top) = inside.iter().copied().max_by(|a, b| m.v[*a].total_cmp(&m.v[*b])).filter(|t| m.v[*t] > 0.0) else { return b };
    let least = m.v[top] * 0.5;
    let (mut seen, mut todo) = (vec![false; w * h], vec![top]);
    seen[top] = true;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    while let Some(i) = todo.pop() {
        let (x, y) = (i % w, i / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        let near = [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)];
        for j in near.into_iter().flatten().filter(|j| m.v[*j] >= least) {
            if !std::mem::replace(&mut seen[j], true) {
                todo.push(j)
            }
        }
    }
    let (fw, fh) = (w as f32, h as f32);
    Box2 { x: x0 as f32 / fw, y: y0 as f32 / fh, w: (x1 - x0) as f32 / fw, h: (y1 - y0) as f32 / fh }
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReframeOptions {
    /// Width / height of the new frame.
    pub aspect: f64,
    /// Share of the new frame kept free around the subject.
    pub margin: f64,
    /// 1 = as large as the source allows; larger values may move closer to a small subject.
    pub max_zoom: f64,
    /// Height of the subject's head in the new frame that a closer framing aims at (only with max_zoom > 1).
    pub head: f64,
    /// Lock one axis.
    pub pan: bool,
    pub tilt: bool,
}
impl Default for ReframeOptions {
    fn default() -> Self {
        ReframeOptions { aspect: 9.0 / 16.0, margin: 0.08, max_zoom: 1.0, head: 0.22, pan: true, tilt: true }
    }
}
/// What one frame shows: the center of the crop and its width, as fractions of the source picture.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub frame: i64,
    pub center: P2,
    pub width: f64,
    pub height: f64,
    /// The subject with its margin fits into the crop.
    pub fits: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReframePath {
    /// Width / height of the source.
    pub source_aspect: f64,
    pub options: ReframeOptions,
    /// One per frame, consecutive.
    pub crops: Vec<Crop>,
    /// First frames of shots: the crop may jump there and nowhere else.
    pub cuts: Vec<i64>,
}

/// The main subject of a shot, frame by frame.
struct Subject {
    /// Must be seen: (x0, y0, x1, y1), normalized; None = nothing seen around here.
    must: Vec<Option<[f64; 4]>>,
    /// Typical height of the head.
    head: f64,
}
/// Follows the interests of a shot and picks the ones the frame is about.
fn subject(seen: &[Sighting], first: i64, last: i64) -> Subject {
    let n = (last - first + 1) as usize;
    let own: Vec<&Sighting> = seen.iter().filter(|s| s.frame >= first && s.frame <= last).collect();
    // link boxes of the same kind over time
    struct Thread {
        kind: Kind,
        at: Vec<(i64, Box2)>,
        score: f32,
    }
    let mut threads: Vec<Thread> = vec![];
    for s in &own {
        let mut used = vec![false; threads.len()];
        for i in &s.interests {
            let best = (0..threads.len())
                .filter(|k| !used[*k] && threads[*k].kind == i.kind)
                .map(|k| {
                    let l = threads[k].at.last().unwrap().1;
                    let (a, b) = (l.center(), i.bounds.center());
                    ((a[0] - b[0]).hypot(a[1] - b[1]) / l.h.max(i.bounds.h).max(0.02), k)
                })
                .filter(|d| d.0 < 1.3)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            // large, central and steady things matter; faces more than bodies, bodies more than shiny spots
            let c = i.bounds.center();
            let central = 1.0 - 0.5 * ((c[0] - 0.5).powi(2) + (c[1] - 0.5).powi(2)).sqrt();
            let kind = match i.kind {
                Kind::Object => 6.0,
                Kind::Face => 2.0,
                Kind::Person => 1.0,
                Kind::Salient => 0.25,
            };
            let score = kind * i.weight * i.bounds.area().sqrt() * central;
            match best {
                Some((_, k)) => {
                    used[k] = true;
                    threads[k].at.push((s.frame, i.bounds));
                    threads[k].score += score;
                }
                None => {
                    threads.push(Thread { kind: i.kind, at: vec![(s.frame, i.bounds)], score });
                    used.push(true);
                }
            }
        }
    }
    let mut must = vec![None; n];
    let Some(main) = threads.iter().max_by(|a, b| a.score.total_cmp(&b.score)) else { return Subject { must, head: 0.0 } };
    // everybody who matters nearly as much is kept together with the main subject, as far as the frame allows (decided later per frame)
    let cast: Vec<&Thread> = threads.iter().filter(|t| t.kind == main.kind && t.score > main.score * 0.45).collect();
    let mut heads: Vec<f64> = vec![];
    for (i, m) in must.iter_mut().enumerate() {
        let f = first + i as i64;
        let mut b: Option<[f64; 4]> = None;
        for t in &cast {
            let k = t.at.partition_point(|a| a.0 <= f);
            // between two sightings the box moves evenly; far from any sighting nobody is there
            let v = match (k.checked_sub(1).map(|k| t.at[k]), t.at.get(k)) {
                (Some(a), Some(b)) if b.0 - a.0 <= 90 => a.1.lerp(&b.1, (f - a.0) as f32 / (b.0 - a.0).max(1) as f32),
                (Some(a), _) if f - a.0 <= 30 => a.1,
                (_, Some(b)) if b.0 - f <= 30 => b.1,
                _ => continue,
            };
            let r = match t.kind {
                // the whole head with some hair, and where the body is
                Kind::Face => [v.x - v.w * 0.35, v.y - v.h * 0.55, v.r() + v.w * 0.35, v.b() + v.h * 0.35],
                _ => [v.x, v.y, v.r(), v.b()],
            }
            .map(|v| v as f64);
            if t.kind == Kind::Face {
                heads.push(v.h as f64 * 1.5);
            }
            b = Some(match b {
                Some(o) => [o[0].min(r[0]), o[1].min(r[1]), o[2].max(r[2]), o[3].max(r[3])],
                None => r,
            });
        }
        *m = b.map(|b| [b[0].max(0.0), b[1].max(0.0), b[2].min(1.0), b[3].min(1.0)]);
    }
    heads.sort_by(f64::total_cmp);
    Subject { head: heads.get(heads.len() / 2).copied().unwrap_or(0.0), must }
}
/// Takes detector noise out of a box sequence without moving its edges inwards by more than the noise.
fn calm(v: &mut [Option<[f64; 4]>]) {
    let src = v.to_vec();
    for i in 0..src.len() {
        let near: Vec<[f64; 4]> = src[i.saturating_sub(3)..(i + 4).min(src.len())].iter().flatten().copied().collect();
        if src[i].is_some() && near.len() >= 3 {
            v[i] = Some(std::array::from_fn(|k| near.iter().map(|b| b[k]).sum::<f64>() / near.len() as f64));
        }
    }
}
impl ReframePath {
    /// Plans frames `first..=last` of a source with the given aspect. `cuts`: first frames of shots inside the range (they are kept exactly).
    pub fn plan(seen: &[Sighting], first: i64, last: i64, cuts: &[i64], source_aspect: f64, o: &ReframeOptions) -> Result<ReframePath> {
        ensure!(first <= last, "no frames to reframe");
        ensure!((0.1..=10.0).contains(&o.aspect) && (0.1..=10.0).contains(&source_aspect), "aspect {} is outside 0.1..10", o.aspect);
        ensure!((0.0..0.45).contains(&o.margin), "margin {} is outside 0..0.45", o.margin);
        ensure!((1.0..=8.0).contains(&o.max_zoom), "max_zoom {} is outside 1..8", o.max_zoom);
        let mut edges: Vec<i64> = std::iter::once(first).chain(cuts.iter().copied().filter(|c| *c > first && *c <= last)).collect();
        edges.sort_unstable();
        edges.dedup();
        // the largest crop of the new shape
        let (w1, h1) = if o.aspect < source_aspect { (o.aspect / source_aspect, 1.0) } else { (1.0, source_aspect / o.aspect) };
        let mut crops = vec![];
        for (k, a) in edges.iter().enumerate() {
            let b = edges.get(k + 1).map(|e| e - 1).unwrap_or(last);
            let mut s = subject(seen, *a, b);
            calm(&mut s.must);
            // how close: one zoom per shot, so that the picture does not breathe
            let room = s
                .must
                .iter()
                .flatten()
                .map(|m| ((m[2] - m[0]) / (w1 * (1.0 - 2.0 * o.margin))).max((m[3] - m[1]) / (h1 * (1.0 - 2.0 * o.margin))))
                .fold(0.0, f64::max);
            let wish = if s.head > 0.0 { (o.head * h1 / s.head).recip() } else { 1.0 };
            let zoom = if o.max_zoom > 1.0 && room > 0.0 { wish.recip().min(1.0 / room.max(1e-3)).clamp(1.0, o.max_zoom) } else { 1.0 };
            let (w, h) = (w1 / zoom, h1 / zoom);
            let n = s.must.len();
            let axis = |lo_i: usize, hi_i: usize, size: f64, on: bool| -> Result<(Vec<f64>, Vec<bool>)> {
                // left (top) edge of the crop
                let free = 1.0 - size;
                if free < 2e-4 || !on {
                    // it does not move: whether the subject is inside is said, not assumed
                    let x = free.max(0.0) * 0.5;
                    let inside = s
                        .must
                        .iter()
                        .map(|m| m.is_none_or(|b| b[lo_i].max(0.0) >= x - 1e-6 && b[hi_i].min(1.0) <= x + size + 1e-6))
                        .collect();
                    return Ok((vec![x; n], inside));
                }
                let m = o.margin * size;
                let (mut lo, mut hi, mut fits, mut target) = (vec![0.0; n], vec![free; n], vec![true; n], vec![free * 0.5; n]);
                let mut last_target = None;
                for i in 0..n {
                    match s.must[i] {
                        Some(b) => {
                            let (a, c) = (b[hi_i] + m - size, b[lo_i] - m);
                            let mid = ((b[lo_i] + b[hi_i] - size) * 0.5).clamp(0.0, free);
                            target[i] = mid;
                            last_target = Some(mid);
                            if a <= c {
                                (lo[i], hi[i]) = (a.clamp(0.0, free), c.clamp(0.0, free));
                            } else {
                                // larger than the frame: its middle, with a little play
                                fits[i] = false;
                                (lo[i], hi[i]) = (mid - size * 0.02, mid + size * 0.02);
                            }
                        }
                        // nobody there: stay where the subject was
                        None => target[i] = last_target.unwrap_or(free * 0.5),
                    }
                    let play = (free * 0.01).max(1e-4);
                    if hi[i] - lo[i] < play {
                        let c = (lo[i] + hi[i]) * 0.5;
                        (lo[i], hi[i]) = (c - play * 0.5, c + play * 0.5);
                    }
                    // strictly inside the picture, for the solver
                    lo[i] = lo[i].max(-1e-5);
                    hi[i] = hi[i].min(free + 1e-5);
                    if hi[i] - lo[i] < play * 0.5 {
                        if lo[i] <= 0.0 { hi[i] = lo[i] + play * 0.5 } else { lo[i] = hi[i] - play * 0.5 }
                    }
                }
                // frames before the first sighting look where it will be
                if let Some(i) = s.must.iter().position(|m| m.is_some()) {
                    let t = target[i];
                    target[..i].fill(t);
                }
                let x = corridor(&lo, &hi, &target, 0.004, Smoothness::CINEMATIC, 1.0 / 1920.0)?;
                Ok((x.into_iter().map(|v| v.clamp(0.0, free)).collect(), fits))
            };
            let (x, fx) = axis(0, 2, w, o.pan)?;
            let (y, fy) = axis(1, 3, h, o.tilt)?;
            crops.extend((0..n).map(|i| Crop {
                frame: a + i as i64,
                center: [x[i] + w * 0.5, y[i] + h * 0.5],
                width: w,
                height: h,
                fits: fx[i] && fy[i],
            }));
        }
        Ok(ReframePath { source_aspect, options: *o, crops, cuts: edges[1..].to_vec() })
    }
    pub fn at(&self, frame: i64) -> Option<&Crop> {
        let first = self.crops.first()?.frame;
        self.crops.get(usize::try_from(frame - first).ok()?)
    }
    /// Share of the frames in which the subject fits into the crop with its margin.
    pub fn kept(&self) -> f64 {
        self.crops.iter().filter(|c| c.fits).count() as f64 / self.crops.len().max(1) as f64
    }
    /// Keyframes of the clip parameters `position` (sequence pixels) and `zoom` that show the crops in a sequence of `seq` pixels, for a source of
    /// `src` display pixels with the clip's current scaling mode. `at`: (key time, source frame) pairs the clip shows (`keys::clip_frames`).
    /// `tolerance`: sequence pixels.
    pub fn keys(&self, clip: &Clip, src: (f64, f64), seq: (f64, f64), at: &[(Time, i64)], tolerance: f64) -> Result<ReframeKeys> {
        ensure!(src.0 > 0.0 && src.1 > 0.0 && seq.0 > 0.0 && seq.1 > 0.0, "empty picture");
        let s = schemas::clip_video();
        let now = clip.local_time(clip.start);
        for id in ["rotation", "pitch", "yaw", "anchor", "distort", "distort_edge"] {
            ensure!(
                !clip.video.animated(id) && clip.video.is_default(id),
                "the clip's {id} is changed: what it shows is not where its source says; reset it first"
            );
        }
        // a mirrored picture moves the other way
        let flip = [schemas::cv::FLIP_H, schemas::cv::FLIP_V].map(|i| if clip.video.b(s, i, now) { -1.0 } else { 1.0 });
        let fit = clip.video.i(s, schemas::cv::FIT, now);
        // the size of the layer before zooming, as the renderer computes it
        let (kx, ky) = match fit {
            1 => {
                let k = (seq.0 / src.0).max(seq.1 / src.1);
                (k, k)
            }
            2 => (seq.0 / src.0, seq.1 / src.1),
            3 => (1.0, 1.0),
            _ => {
                let k = (seq.0 / src.0).min(seq.1 / src.1);
                (k, k)
            }
        };
        let layer = (src.0 * kx, src.1 * ky);
        let rows: Vec<(Time, i64, [f64; 4])> = at
            .iter()
            .filter_map(|(t, f)| {
                let c = self.at(*f)?;
                let zoom = [seq.0 / (c.width * layer.0), seq.1 / (c.height * layer.1)];
                Some((
                    *t,
                    *f,
                    [
                        -(c.center[0] - 0.5) * layer.0 * zoom[0] * flip[0],
                        -(c.center[1] - 0.5) * layer.1 * zoom[1] * flip[1],
                        zoom[0],
                        zoom[1],
                    ],
                ))
            })
            .collect();
        ensure!(!rows.is_empty(), "the clip shows none of the reframed frames");
        // shots are keyed one by one; the last key of a shot holds until the cut
        let shot = |f: i64| self.cuts.partition_point(|c| *c <= f);
        let (mut position, mut zoom): (Vec<Keyframe>, Vec<Keyframe>) = (vec![], vec![]);
        let mut i = 0;
        while i < rows.len() {
            let mut j = i;
            // a retimed clip may run backwards or stand still; a jump over a cut always splits
            while j + 1 < rows.len() && shot(rows[j + 1].1) == shot(rows[i].1) && (rows[j + 1].1 - rows[j].1).abs() <= 60 {
                j += 1;
            }
            let t: Vec<Time> = rows[i..=j].iter().map(|r| r.0).collect();
            let p: Vec<[f64; 2]> = rows[i..=j].iter().map(|r| [r.2[0], r.2[1]]).collect();
            let z = [rows[i].2[2], rows[i].2[3]];
            let mut k = fit_keys(&t, &p, [tolerance.max(1e-3); 2]);
            let mut q = vec![linear(t[0], &z)];
            if let Some(l) = k.last_mut() {
                l.interp = Interp::Hold;
            }
            q[0].interp = Interp::Hold;
            position.extend(k);
            zoom.extend(q);
            i = j + 1;
        }
        Ok(ReframeKeys { position, zoom })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct ReframeKeys {
    pub position: Vec<Keyframe>,
    pub zoom: Vec<Keyframe>,
}
impl ReframeKeys {
    pub fn apply(&self, c: &mut Clip) -> Result<()> {
        let s = schemas::clip_video();
        for (id, keys) in [("position", &self.position), ("zoom", &self.zoom)] {
            if keys.iter().all(|k| k.v == keys[0].v) {
                c.video.reset(id);
                c.video.set(s, id, keys[0].v, None)?;
            } else {
                c.video.replace_keys(s, id, keys.clone())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Rng;
    const A: f64 = 16.0 / 9.0;
    fn face(x: f64, y: f64, h: f64) -> Interest {
        Interest { kind: Kind::Face, bounds: Box2::centered([x as f32, y as f32], (h * 0.75 / A) as f32, h as f32), weight: 0.9 }
    }
    fn sightings(n: i64, step: usize, f: impl Fn(i64) -> Vec<Interest>) -> Vec<Sighting> {
        (0..n).step_by(step).map(|i| Sighting { frame: i, interests: f(i) }).collect()
    }
    fn inside_share(p: &ReframePath, at: impl Fn(i64) -> P2) -> f64 {
        let n = p
            .crops
            .iter()
            .filter(|c| {
                let q = at(c.frame);
                (q[0] - c.center[0]).abs() < c.width * 0.5 && (q[1] - c.center[1]).abs() < c.height * 0.5
            })
            .count();
        n as f64 / p.crops.len() as f64
    }
    /// Largest change of speed between frames, fractions of the picture width.
    fn jerk(p: &ReframePath) -> f64 {
        p.crops
            .windows(3)
            .filter(|w| !p.cuts.contains(&w[1].frame) && !p.cuts.contains(&w[2].frame))
            .map(|w| (w[2].center[0] - 2.0 * w[1].center[0] + w[0].center[0]).abs())
            .fold(0.0, f64::max)
    }
    /// What catches the eye is where it is, not the middle of a box that reaches over half of the picture.
    #[test]
    fn what_catches_the_eye_is_where_it_is() {
        let (w, h) = (1280u32, 720u32);
        for (cx, cy) in [(220.0f32, 360.0f32), (640.0, 300.0), (1000.0, 420.0)] {
            let mut rgb = vec![];
            for y in 0..h {
                for x in 0..w {
                    let d = (x as f32 - cx).hypot(y as f32 - cy);
                    let g = 0.32 + 0.05 * (x as f32 * 0.0105).sin() * (y as f32 * 0.0165).cos();
                    let c = if d < 70.0 { [0.95, 0.5, 0.05] } else { [g, g * 1.05, g * 1.1] };
                    rgb.extend(c.map(|v| (v * 255.0) as u8))
                }
            }
            let v = look(&Picture::from_rgb(w, h, &rgb)).unwrap();
            let b = v.iter().find(|i| i.kind == Kind::Salient).map(|i| i.bounds).unwrap_or_else(|| panic!("nothing at {cx}: {v:?}"));
            let (x, y) = (cx / w as f32, cy / h as f32);
            assert!(b.contains([x, y]) && b.w < 0.3 && b.h < 0.35, "{cx} {cy}: {b:?}");
            assert!((b.x + b.w / 2.0 - x).abs() < 0.08 && (b.y + b.h / 2.0 - y).abs() < 0.08, "{cx} {cy}: {b:?}");
        }
    }
    #[test]
    fn a_walking_person_stays_in_the_frame_and_the_move_is_smooth() {
        let mut r = Rng::new(3);
        let noise: Vec<f64> = (0..600).map(|_| r.normal() * 0.004).collect();
        let x = |f: i64| 0.15 + 0.7 * (f as f64 / 299.0);
        let s = sightings(300, 5, |f| vec![face(x(f) + noise[f as usize], 0.35 + noise[f as usize + 300], 0.12)]);
        let p = ReframePath::plan(&s, 0, 299, &[], A, &ReframeOptions::default()).unwrap();
        assert!((p.crops[0].width - 9.0 / 16.0 / A).abs() < 1e-9 && p.crops.iter().all(|c| c.height == 1.0));
        assert!(inside_share(&p, |f| [x(f), 0.35]) == 1.0 && p.kept() > 0.98, "{} {}", inside_share(&p, |f| [x(f), 0.35]), p.kept());
        assert!(jerk(&p) < 0.0012, "{}", jerk(&p));
        // the crop never leaves the picture
        assert!(p.crops.iter().all(|c| c.center[0] - c.width * 0.5 >= -1e-9 && c.center[0] + c.width * 0.5 <= 1.0 + 1e-9));
    }
    #[test]
    fn somebody_who_only_sways_does_not_move_the_camera() {
        let s = sightings(200, 4, |f| vec![face(0.6 + 0.015 * (f as f64 * 0.1).sin(), 0.4, 0.15)]);
        let p = ReframePath::plan(&s, 0, 199, &[], A, &ReframeOptions::default()).unwrap();
        let (lo, hi) = p.crops.iter().fold((f64::MAX, f64::MIN), |a, c| (a.0.min(c.center[0]), a.1.max(c.center[0])));
        assert!(hi - lo < 0.002 && (lo - 0.6).abs() < 0.08, "{lo} {hi}");
    }
    #[test]
    fn cuts_jump_and_nothing_else_does() {
        let s = sightings(200, 5, |f| vec![face(if f < 100 { 0.2 } else { 0.8 }, 0.4, 0.15)]);
        let p = ReframePath::plan(&s, 0, 199, &[100], A, &ReframeOptions::default()).unwrap();
        assert!((p.at(99).unwrap().center[0] - 0.2).abs() < 0.07 && (p.at(100).unwrap().center[0] - 0.8).abs() < 0.07);
        assert!(p.crops.windows(2).filter(|w| w[1].frame != 100).all(|w| (w[1].center[0] - w[0].center[0]).abs() < 0.001));
        // keys: hold up to the cut, jump exactly on it
        let r = FrameRate::new(25, 1);
        let clip = Clip { dur: r.from_frame(200), ..Default::default() };
        let at: Vec<(Time, i64)> = (0..200).map(|i| (r.from_frame(i), i)).collect();
        let k = p.keys(&clip, (1920.0, 1080.0), (1080.0, 1920.0), &at, 1.0).unwrap();
        let mut c = clip.clone();
        k.apply(&mut c).unwrap();
        assert!(k.position.len() <= 6, "{}", k.position.len());
        let sch = schemas::clip_video();
        // the renderer's geometry: source point u lands at seq/2 + pos + zoom * (u - 0.5) * layer
        let layer = (1080.0, 1080.0 * 1080.0 / 1920.0);
        for f in [0i64, 50, 99, 100, 101, 199] {
            let (pos, zoom) =
                (c.video.v2(sch, schemas::cv::POSITION, r.from_frame(f)), c.video.v2(sch, schemas::cv::ZOOM, r.from_frame(f)));
            let crop = p.at(f).unwrap();
            let left = 540.0 + pos.x as f64 + zoom.x as f64 * (crop.center[0] - crop.width * 0.5 - 0.5) * layer.0;
            let right = 540.0 + pos.x as f64 + zoom.x as f64 * (crop.center[0] + crop.width * 0.5 - 0.5) * layer.0;
            assert!(left.abs() < 2.0 && (right - 1080.0).abs() < 2.0, "{f}: {left} {right}");
            assert!((zoom.y as f64 * layer.1 - 1920.0).abs() < 1.0);
        }
    }
    #[test]
    fn two_people_are_kept_together_while_they_fit() {
        let s = sightings(100, 5, |_| vec![face(0.42, 0.4, 0.12), face(0.58, 0.4, 0.11)]);
        let p = ReframePath::plan(&s, 0, 99, &[], A, &ReframeOptions { aspect: 1.0, ..Default::default() }).unwrap();
        assert!(p.kept() == 1.0 && (p.crops[50].center[0] - 0.5).abs() < 0.06);
        // too far apart for the frame: reported, centered between them
        let s = sightings(100, 5, |_| vec![face(0.1, 0.4, 0.12), face(0.9, 0.4, 0.12)]);
        let p = ReframePath::plan(&s, 0, 99, &[], A, &ReframeOptions::default()).unwrap();
        assert!(p.kept() == 0.0 && (p.crops[50].center[0] - 0.5).abs() < 0.05);
    }
    #[test]
    fn closer_framing_wider_frames_and_missing_subjects() {
        let s = sightings(100, 5, |_| vec![face(0.3, 0.3, 0.06)]);
        let o = ReframeOptions { max_zoom: 2.0, ..Default::default() };
        let p = ReframePath::plan(&s, 0, 99, &[], A, &o).unwrap();
        assert!((p.crops[0].height - 0.5).abs() < 1e-6 && p.crops[0].width < 0.16 && p.kept() == 1.0, "{:?}", p.crops[0]);
        assert!((p.crops[0].width * A / p.crops[0].height - 9.0 / 16.0).abs() < 1e-9);
        // 9:16 -> 16:9 tilts instead of panning
        let s = sightings(100, 5, |f| vec![face(0.5, 0.2 + 0.005 * f as f64, 0.1)]);
        let p = ReframePath::plan(&s, 0, 99, &[], 9.0 / 16.0, &ReframeOptions { aspect: A, ..Default::default() }).unwrap();
        assert!(p.crops.iter().all(|c| c.width == 1.0) && inside_share(&p, |f| [0.5, 0.2 + 0.005 * f as f64]) == 1.0);
        // an axis that may not move: a subject outside is not called kept
        let s = sightings(100, 5, |_| vec![face(0.1, 0.4, 0.12)]);
        let p = ReframePath::plan(&s, 0, 99, &[], A, &ReframeOptions { pan: false, ..Default::default() }).unwrap();
        assert!(p.kept() == 0.0 && p.crops[0].center[0] == 0.5, "{}", p.kept());
        // a mirrored clip shows the same crop; a turned one is refused
        let r = pn_base::FrameRate::new(25, 1);
        let at: Vec<(Time, i64)> = (0..100).map(|i| (r.from_frame(i), i)).collect();
        let p = ReframePath::plan(&s, 0, 99, &[], A, &ReframeOptions::default()).unwrap();
        let mut c = Clip { dur: r.from_frame(100), ..Default::default() };
        let plain = p.keys(&c, (1920.0, 1080.0), (1080.0, 1920.0), &at, 1.0).unwrap();
        c.video.set(schemas::clip_video(), "flip_h", [1.0, 0.0, 0.0, 0.0], None).unwrap();
        let flipped = p.keys(&c, (1920.0, 1080.0), (1080.0, 1920.0), &at, 1.0).unwrap();
        assert!(plain.position[0].v[0] > 1.0 && (plain.position[0].v[0] + flipped.position[0].v[0]).abs() < 1e-3);
        c.video.set_f(schemas::clip_video(), "rotation", 5.0).unwrap();
        assert!(p.keys(&c, (1920.0, 1080.0), (1080.0, 1920.0), &at, 1.0).unwrap_err().to_string().contains("rotation"));
        // nobody there: the middle, still
        let p = ReframePath::plan(&[], 0, 50, &[], A, &ReframeOptions::default()).unwrap();
        assert!(p.crops.iter().all(|c| (c.center[0] - 0.5).abs() < 1e-3));
        assert!(ReframePath::plan(&[], 5, 4, &[], A, &ReframeOptions::default()).is_err());
        assert!(ReframePath::plan(&[], 0, 4, &[], A, &ReframeOptions { max_zoom: 20.0, ..Default::default() }).is_err());
    }
}

// ------------------------------------------------------------------ the crop of a photo
/// How far apart the mean colours of what catches the eye and of the ring around it have to be (0..1 a channel) for it to stand out: the system names a
/// place in the middle of a grey picture too.
const APART: f32 = 0.1;
/// Of what was found, what stands out: faces and people, and what catches the eye where its colour is not that of what is around it.
pub fn standing(p: &Picture, seen: Vec<Interest>) -> Vec<Interest> {
    let (w, h) = (p.w as usize, p.h as usize);
    let mean = |b: &Box2, not: Option<&Box2>| {
        let (x0, y0) = (((b.x.max(0.0)) * w as f32) as usize, ((b.y.max(0.0)) * h as f32) as usize);
        let (x1, y1) = ((((b.x + b.w).min(1.0)) * w as f32) as usize, (((b.y + b.h).min(1.0)) * h as f32) as usize);
        let (mut s, mut n) = ([0f32; 3], 0f32);
        for y in (y0..y1.min(h)).step_by(2) {
            for x in (x0..x1.min(w)).step_by(2) {
                let q = [(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32];
                if not.is_some_and(|o| q[0] >= o.x && q[0] < o.x + o.w && q[1] >= o.y && q[1] < o.y + o.h) {
                    continue;
                }
                let i = (y * w + x) * 4;
                (0..3).for_each(|k| s[k] += p.bgra[i + 2 - k] as f32 / 255.0);
                n += 1.0
            }
        }
        (n > 0.0).then(|| s.map(|v| v / n))
    };
    seen.into_iter()
        .filter(|i| {
            if i.kind != Kind::Salient {
                return true;
            }
            let b = i.bounds;
            let ring = Box2::new(b.x - b.w * 0.5, b.y - b.h * 0.5, b.w * 2.0, b.h * 2.0);
            match (mean(&b, None), mean(&ring, Some(&b))) {
                (Some(a), Some(o)) => (0..3).map(|k| (a[k] - o[k]).powi(2)).sum::<f32>().sqrt() > APART,
                _ => false,
            }
        })
        .collect()
}
/// The heads around the faces that the system finds (of what is no face, its box), within the picture: the box of a face is from the brows to the chin, and
/// hair, ears and the forehead are seen as part of it (a crop that cuts them cuts the face). Of two faces that are close, each head ends half way between them.
fn heads(seen: &[Interest]) -> Vec<Box2> {
    let face = |i: usize| seen[i].kind == Kind::Face;
    let around: Vec<Box2> = seen.iter().map(|x| x.bounds).map(|b| Box2::new(b.x - b.w * 0.2, b.y - b.h * 0.35, b.w * 1.4, b.h * 1.5)).collect();
    let mut out = around.clone();
    for i in (0..seen.len()).filter(|i| face(*i)) {
        for j in (0..seen.len()).filter(|j| *j != i && face(*j) && around[i].intersect(&around[*j]).area() > 0.0) {
            let (a, b) = (seen[i].bounds, seen[j].bounds);
            let (ca, cb) = (a.center(), b.center());
            let h = &mut out[i];
            // (beside each other, or one above the other)
            if (cb[0] - ca[0]).abs() >= (cb[1] - ca[1]).abs() {
                let (l, r) = if cb[0] > ca[0] { (h.x, h.r().min((a.r() + b.x) * 0.5)) } else { (h.x.max((b.r() + a.x) * 0.5), h.r()) };
                (h.x, h.w) = (l, (r - l).max(0.0))
            } else {
                let (t, d) = if cb[1] > ca[1] { (h.y, h.b().min((a.b() + b.y) * 0.5)) } else { (h.y.max((b.b() + a.y) * 0.5), h.b()) };
                (h.y, h.h) = (t, (d - t).max(0.0))
            }
        }
    }
    out.iter().zip(seen).map(|(h, x)| if x.kind == Kind::Face { h.intersect(&Box2::FULL) } else { x.bounds }).collect()
}
/// A crop (shares of the photo) cuts a face in two: more than a sliver of its head is in it, and less than all of it.
fn cuts_a_face(seen: &[Interest], r: [f64; 4]) -> bool {
    let b = Box2::new(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32);
    seen.iter().zip(heads(seen)).filter(|(x, _)| x.kind == Kind::Face).any(|(_, h)| (0.02..=0.97).contains(&((h.intersect(&b).area() / h.area().max(1e-9)) as f64)))
}
/// A crop that would be all of a photo (`full`), nearer by `size` where something stands out, where that lies best: unless every crop of that size cuts a
/// face in two that all of it keeps whole, and then it stays all of it. Nothing stands out: all of it.
pub fn nearer(seen: &[Interest], full: [f64; 4], size: [f64; 2], fits: impl Fn([f64; 4]) -> bool) -> [f64; 4] {
    if seen.is_empty() {
        return full;
    }
    match composed(seen, size, fits) {
        Some(r) if cuts_a_face(seen, r) && !cuts_a_face(seen, full) => full,
        r => r.unwrap_or(full),
    }
}
/// Where a crop of `size` (shares of the photo) lies best on what is in it: no face cut in two, people and what catches the eye inside, the main one on a line
/// of thirds or in the middle (a face a third from the top), and otherwise near the middle of the photo. `fits`: whether a crop lies on the photo (one that is
/// turned has less room). None: no place fits.
pub fn composed(seen: &[Interest], size: [f64; 2], fits: impl Fn([f64; 4]) -> bool) -> Option<[f64; 4]> {
    let [w, h] = size;
    let steps = |room: f64| if room > 1e-6 { 60 } else { 0 };
    let (nx, ny) = (steps(1.0 - w), steps(1.0 - h));
    let main = seen.iter().max_by(|a, b| {
        let k = |i: &Interest| i.weight as f64 * (i.bounds.area() as f64).sqrt() * match i.kind { Kind::Face => 3.0, Kind::Person => 2.0, _ => 1.0 };
        k(a).total_cmp(&k(b))
    });
    let heads = heads(seen);
    let mut best: Option<(f64, [f64; 4])> = None;
    for j in 0..=ny {
        for i in 0..=nx {
            let r = [if nx > 0 { (1.0 - w) * i as f64 / nx as f64 } else { (1.0 - w) * 0.5 }, if ny > 0 { (1.0 - h) * j as f64 / ny as f64 } else { (1.0 - h) * 0.5 }, w, h];
            if !fits(r) {
                continue;
            }
            let b = Box2::new(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32);
            let share = |x: &Box2| (x.intersect(&b).area() / x.area().max(1e-9)) as f64;
            let inside = |i: &Interest| share(&i.bounds);
            let mut s = 0.0;
            for (x, head) in seen.iter().zip(&heads) {
                let (k, q) = (x.weight as f64, inside(x));
                s += match x.kind {
                    // (what is cut of the head: a sliver at the edge less than half of it)
                    Kind::Face => match share(head) {
                        h if h > 0.97 => 3.0 * k,
                        h if h > 0.02 => -1.5 * k - 6.0 * k * (2.0 * h.min(1.0 - h)).min(1.0),
                        _ => -1.5 * k,
                    },
                    Kind::Person => 2.0 * k * q - if q > 0.05 && q < 0.6 { k } else { 0.0 },
                    _ => 1.5 * k * q - if q > 0.05 && q < 0.9 { 0.5 * k } else { 0.0 },
                }
            }
            if let Some(m) = main.filter(|m| inside(m) > 0.5) {
                let c = m.bounds.center();
                let (u, v) = ((c[0] as f64 - r[0]) / w, (c[1] as f64 - r[1]) / h);
                let near = |t: f64| [1.0 / 3.0, 0.5, 2.0 / 3.0].iter().map(|l| (t - l).abs()).fold(f64::MAX, f64::min);
                s -= 2.0 * near(u) + 2.0 * if m.kind == Kind::Face { (v - 1.0 / 3.0).abs() } else { near(v) };
            }
            s -= 0.2 * (r[0] + w * 0.5 - 0.5).hypot(r[1] + h * 0.5 - 0.5);
            if best.is_none_or(|x| s > x.0) {
                best = Some((s, r))
            }
        }
    }
    best.map(|x| x.1)
}

#[cfg(test)]
mod composed_tests {
    use super::*;
    fn one(kind: Kind, x: f32, y: f32, w: f32, h: f32) -> Interest {
        Interest { kind, bounds: Box2::new(x, y, w, h), weight: 1.0 }
    }
    /// An upright crop of a wide photo goes where the person is, the face a third from the top; with nothing in it, it stays in the middle.
    #[test]
    fn the_crop_goes_where_somebody_is() {
        let seen = [one(Kind::Face, 0.12, 0.2, 0.08, 0.14), one(Kind::Person, 0.08, 0.15, 0.16, 0.85)];
        let r = composed(&seen, [0.375, 1.0], |_| true).unwrap();
        assert!(r[0] <= 0.12 && r[0] + r[2] >= 0.2, "{r:?}");
        let r = composed(&[], [0.375, 1.0], |_| true).unwrap();
        assert!((r[0] + r[2] * 0.5 - 0.5).abs() < 0.02, "{r:?}");
    }
    /// What the system names in the middle of a grey picture or of a gradient does not stand out; a red disc on blue does.
    #[test]
    fn what_has_the_colours_around_it_does_not_stand_out() {
        let (w, h) = (300u32, 200u32);
        let pic = |f: &dyn Fn(u32, u32) -> [u8; 3]| Picture { w, h, bgra: (0..w * h).flat_map(|i| { let c = f(i % w, i / w); [c[2], c[1], c[0], 255] }).collect() };
        let middle = Interest { kind: Kind::Salient, bounds: Box2::new(0.4, 0.3, 0.2, 0.3), weight: 0.45 };
        assert!(standing(&pic(&|_, _| [128, 128, 128]), vec![middle]).is_empty());
        assert!(standing(&pic(&|x, y| [(x * 255 / w) as u8, (y * 255 / h) as u8, 120]), vec![middle]).is_empty());
        let disc = Interest { kind: Kind::Salient, bounds: Box2::new(0.17, 0.25, 0.33, 0.5), weight: 0.55 };
        assert_eq!(standing(&pic(&|x, y| if (x as f32 - 100.0).hypot(y as f32 - 100.0) < 45.0 { [230, 60, 40] } else { [70, 90, 110] }), vec![disc]).len(), 1);
        let face = Interest { kind: Kind::Face, ..middle };
        assert_eq!(standing(&pic(&|_, _| [128, 128, 128]), vec![face]).len(), 1);
    }
    /// Of two faces that touch, a crop that has room for one of them goes between them: the hair of the other is out, not a sliver of it in.
    #[test]
    fn between_faces_that_touch() {
        let seen = [one(Kind::Face, 0.25, 0.2, 0.24, 0.35), one(Kind::Face, 0.47, 0.23, 0.23, 0.34)];
        let r = composed(&seen, [0.374, 1.0], |_| true).unwrap();
        assert!((0.475..0.49).contains(&r[0]) || (0.47..0.485).contains(&(r[0] + r[2])), "{r:?}");
    }
    /// Faces at both sides of a photo that every crop four fifths as large cuts: it is not come nearer to. Where one fits, it is.
    #[test]
    fn nearer_where_no_face_is_cut() {
        let full = [0.0, 0.0, 1.0, 1.0];
        let both = [one(Kind::Face, 0.05, 0.3, 0.15, 0.2), one(Kind::Face, 0.8, 0.3, 0.15, 0.2)];
        assert_eq!(nearer(&both, full, [0.8, 0.8], |_| true), full);
        let r = nearer(&both[..1], full, [0.8, 0.8], |_| true);
        assert!((r[2] - 0.8).abs() < 1e-9 && r[0] <= 0.02, "{r:?}");
        assert_eq!(nearer(&[], full, [0.8, 0.8], |_| true), full);
    }
    /// Of two faces neither is cut in two where both fit; a square of a tall photo keeps the face a third from its top.
    #[test]
    fn no_face_is_cut() {
        let seen = [one(Kind::Face, 0.3, 0.3, 0.1, 0.15), one(Kind::Face, 0.6, 0.32, 0.1, 0.15)];
        let r = composed(&seen, [0.5, 1.0], |_| true).unwrap();
        let b = Box2::new(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32);
        assert!(seen.iter().all(|f| { let q = f.bounds.intersect(&b).area() / f.bounds.area(); q > 0.97 }), "{r:?}");
        let r = composed(&[one(Kind::Face, 0.45, 0.5, 0.1, 0.06)], [1.0, 0.5625], |_| true).unwrap();
        let v = (0.53 - r[1]) / r[3];
        assert!((v - 1.0 / 3.0).abs() < 0.05, "{v} {r:?}");
    }
}
