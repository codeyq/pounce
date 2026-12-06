//! Cameras that say how they turned: what the sensor of a recording read becomes the path of the camera, row by row.
//!
//! The pictures have the last word. How far the clock of the sensor is from that of the pictures, which way the sensor lies in the camera and, where the
//! file does not say it, the focal length are found by following the pictures through a few stretches of the recording and comparing. A recording whose
//! pictures move otherwise than its readings say is refused: steadied by the camera, or not its readings.
//!
//! Axes: x right, y down, z into the scene. Angles turn by the right hand; a point that stands at `X` in the world lies at `turn * X` for the camera.
use crate::camera::*;
use crate::frames::Ctl;
use crate::geom::*;
use pn_base::*;
use pn_demux::motion::Turning;
use pn_media::VideoSource;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

pub type Quat = [f64; 4];
pub type V3 = [f64; 3];
pub fn times(a: Quat, b: Quat) -> Quat {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}
pub fn back(q: Quat) -> Quat {
    [q[0], -q[1], -q[2], -q[3]]
}
/// The turn about an axis by its length, radians.
pub fn turn(v: V3) -> Quat {
    let a = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let k = if a < 1e-9 { 0.5 } else { (a * 0.5).sin() / a };
    [(a * 0.5).cos(), v[0] * k, v[1] * k, v[2] * k]
}
/// The other way round, the short way.
pub fn axis(q: Quat) -> V3 {
    let q = if q[0] < 0.0 { q.map(|v| -v) } else { q };
    let s = (q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    let k = if s < 1e-12 { 2.0 } else { 2.0 * s.atan2(q[0]) / s };
    [q[1] * k, q[2] * k, q[3] * k]
}
fn unit(q: Quat) -> Quat {
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if n > 1e-12 { q.map(|v| v / n) } else { [1.0, 0.0, 0.0, 0.0] }
}
pub fn matrix(q: Quat) -> Mat3 {
    let [w, x, y, z] = unit(q);
    Mat3([
        1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y),
        2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x),
        2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y),
    ])
}
/// The turn that a matrix makes, as axis and angle.
pub fn axis_of(m: &Mat3) -> V3 {
    let m = m.0;
    let t = m[0] + m[4] + m[8];
    let q = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        [s * 0.25, (m[7] - m[5]) / s, (m[2] - m[6]) / s, (m[3] - m[1]) / s]
    } else if m[0] > m[4] && m[0] > m[8] {
        let s = (1.0 + m[0] - m[4] - m[8]).max(0.0).sqrt() * 2.0;
        [(m[7] - m[5]) / s, s * 0.25, (m[1] + m[3]) / s, (m[2] + m[6]) / s]
    } else if m[4] > m[8] {
        let s = (1.0 + m[4] - m[0] - m[8]).max(0.0).sqrt() * 2.0;
        [(m[2] - m[6]) / s, (m[1] + m[3]) / s, s * 0.25, (m[5] + m[7]) / s]
    } else {
        let s = (1.0 + m[8] - m[0] - m[4]).max(0.0).sqrt() * 2.0;
        [(m[3] - m[1]) / s, (m[2] + m[6]) / s, (m[5] + m[7]) / s, s * 0.25]
    };
    axis(unit(q))
}
/// What a turn of the camera does to its picture: centred points in heights, focal lengths in heights before and after.
pub fn seen(m: &Mat3, from: f64, to: f64) -> Mat3 {
    normalized(&scaling(to, to).mul(m).mul(&scaling(1.0 / from, 1.0 / from)))
}

/// The turn behind what `seen` makes of one focal length.
pub fn unseen(m: &Mat3, f: f64) -> Mat3 {
    let s = [f, f, 1.0];
    let m: [f64; 9] = std::array::from_fn(|k| m.0[k] * s[k % 3] / s[k / 3]);
    let d = det(&m).abs().cbrt().max(1e-9);
    Mat3(m.map(|v| v / d))
}
fn det(m: &[f64; 9]) -> f64 {
    m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6])
}

/// Rows of a frame with a turn of their own.
pub const ROWS: usize = 17;
/// Angle from the axis -> distance from the middle over the focal length.
pub fn bent(k: &[f64; 4], a: f64) -> f64 {
    let t = a * a;
    a * (1.0 + t * (k[0] + t * (k[1] + t * (k[2] + t * k[3]))))
}
/// The other way: as far as it grows.
pub fn unbent(k: &[f64; 4], r: f64) -> f64 {
    let mut a = r.min(1.5);
    for _ in 0..12 {
        let t = a * a;
        let d = 1.0 + t * (3.0 * k[0] + t * (5.0 * k[1] + t * (7.0 * k[2] + t * 9.0 * k[3])));
        if d.abs() < 1e-3 {
            break;
        }
        a = (a - (bent(k, a) - r) / d).clamp(0.0, 3.1);
    }
    a
}
/// Direction of a centred point over the focal length.
pub fn ray(k: Option<&[f64; 4]>, p: P2) -> V3 {
    let r = p[0].hypot(p[1]);
    match k {
        Some(k) if r > 1e-9 => {
            let a = unbent(k, r);
            [p[0] / r * a.sin(), p[1] / r * a.sin(), a.cos()]
        }
        _ => [p[0], p[1], 1.0],
    }
}
pub fn point(k: Option<&[f64; 4]>, d: V3) -> Option<P2> {
    let s = d[0].hypot(d[1]);
    match k {
        Some(k) if s > 1e-12 => {
            let r = bent(k, s.atan2(d[2])) / s;
            Some([d[0] * r, d[1] * r])
        }
        _ => (d[2] > 1e-6).then(|| [d[0] / d[2], d[1] / d[2]]),
    }
}

/// Where the focal length is from.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocalFrom {
    #[default]
    File,
    /// A person said it.
    Given,
    /// Found by following the picture.
    Picture,
}
/// What a path that was recorded has beyond one that was measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Gyro {
    /// Whose data it is.
    pub from: String,
    /// Seconds that were added to the clock of the sensor's readings to find those of a picture.
    pub sync: f64,
    /// Share of what the picture does that the readings explain; None: it stands too still to say.
    pub agrees: Option<f32>,
    pub focal_from: FocalFrom,
    /// The sensor lies as the file says; otherwise as the picture shows.
    pub as_said: bool,
    pub lens: Option<[f64; 4]>,
    /// The sensor's rows are columns of the upright picture.
    pub across: bool,
    /// Per frame: focal length in heights, the turn of the camera at the middle row, and how much further it had turned at each row.
    pub focal: Vec<f32>,
    pub turns: Vec<[f32; 4]>,
    pub rows: Vec<[[f32; 3]; ROWS]>,
}

/// What a file says about frames `first..`, with the times of those frames.
pub struct Recorded {
    pub turning: Turning,
    first: i64,
    /// Seconds on the media clock.
    times: Vec<f64>,
}
/// What a file has recorded of its camera for a range of frames. The reason where it has nothing that can be used.
pub fn read(path: &Path, stream: u32, first: i64, last: i64) -> Result<Recorded> {
    let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let c = pn_demux::open(path).with_context(|| format!("{name}: no motion data can be read"))?;
    let t = c.nth(pn_demux::Kind::Video, stream).with_context(|| format!("{name} has no video stream {stream}"))?;
    let ix = pn_demux::frame_index(t);
    let at = |i: i64| ix.frames.get(i.clamp(0, ix.frames.len() as i64 - 1) as usize).map_or(0.0, |f| f.1.secs());
    ensure!(!ix.frames.is_empty() && first <= last, "{name}: no frames");
    let Some(turning) = pn_demux::motion::turning(&c, path, at(first), at(last))? else {
        match pn_demux::motion::says_turning(&c) {
            Some(who) => bail!("{name}: its {who} metadata has no readings of a gyroscope in this range"),
            None => bail!("{name}: the file holds no readings of a gyroscope"),
        }
    };
    ensure!(!turning.steadied, "{name}: the camera has steadied these pictures itself; its {} data says how it was held, not how the picture moves", turning.from);
    Ok(Recorded { turning, first, times: (first..=last).map(at).collect() })
}

/// What a person says beside the file.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Given {
    /// Focal length in heights of the picture.
    pub focal: Option<f64>,
    /// Seconds that the readings are late.
    pub sync: Option<f64>,
    pub readout: Readout,
}

/// Readings that can be asked for any time.
struct Sensor {
    t: Vec<f64>,
    /// Sum of the turning, small angles, since the first reading.
    sum: Vec<V3>,
    w: Vec<V3>,
}
impl Sensor {
    fn new(mut r: Vec<(f64, V3)>) -> Sensor {
        r.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sum = Vec::with_capacity(r.len());
        let mut s = [0.0; 3];
        for (i, (t, w)) in r.iter().enumerate() {
            if i > 0 {
                let dt = t - r[i - 1].0;
                (0..3).for_each(|k| s[k] += (w[k] + r[i - 1].1[k]) * 0.5 * dt);
            }
            sum.push(s)
        }
        Sensor { t: r.iter().map(|x| x.0).collect(), w: r.iter().map(|x| x.1).collect(), sum }
    }
    /// What lies between two readings is even.
    fn at(&self, t: f64) -> V3 {
        let i = self.t.partition_point(|x| *x <= t).clamp(1, self.t.len() - 1);
        let (a, b) = (self.t[i - 1], self.t[i]);
        let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
        // the integral of a straight line between two readings
        let (u, v, d) = (self.w[i - 1], self.w[i], b - a);
        std::array::from_fn(|c| self.sum[i - 1][c] + d * (u[c] * k + (v[c] - u[c]) * k * k * 0.5))
    }
    fn covers(&self, t: f64) -> bool {
        let i = self.t.partition_point(|x| *x <= t);
        // a hole of more than a tenth of a second is one
        t >= self.t[0] - 0.005 && t <= self.t[self.t.len() - 1] + 0.005 && (i == 0 || i == self.t.len() || self.t[i] - self.t[i - 1] < 0.1)
    }
}
/// Turning as it was read: several where it is not known of which of two it speaks.
fn sensors(t: &Turning) -> Vec<Sensor> {
    if t.gyro.len() >= 2 {
        return vec![Sensor::new(t.gyro.clone())];
    }
    let of = |f: &dyn Fn(Quat, Quat) -> V3| {
        let r = t.turned.windows(2).filter(|w| w[1].0 > w[0].0).map(|w| {
            let d = w[1].0 - w[0].0;
            (w[0].0 + d * 0.5, f(w[0].1, w[1].1).map(|v| v / d))
        });
        Sensor::new(r.collect())
    };
    // orientations of the body in the world, or of the world for the body
    vec![of(&|a, b| axis(times(back(a), b))), of(&|a, b| axis(times(b, back(a))).map(|v| -v))].into_iter().filter(|s| s.t.len() >= 2).collect()
}
/// The 24 ways in which a sensor can lie along the axes of a camera; `mirrored`: those of a log that has one of its axes the wrong way round, which no sensor lies in.
fn lies(mirrored: bool) -> Vec<Mat3> {
    let mut o = vec![];
    for p in [[0, 1, 2], [1, 2, 0], [2, 0, 1], [0, 2, 1], [2, 1, 0], [1, 0, 2]] {
        for s in 0..8 {
            let mut m = [0.0; 9];
            for (r, c) in p.iter().enumerate() {
                m[r * 3 + c] = if s >> r & 1 == 1 { -1.0 } else { 1.0 }
            }
            if (det(&m) > 0.0) != mirrored {
                o.push(Mat3(m))
            }
        }
    }
    o
}
/// What the picture did between two frames, as the turn that would have done it: shift down and left in heights, roll in radians.
struct Step {
    from: f64,
    to: f64,
    p: V3,
}
/// What the pictures and the readings have in common.
#[derive(Copy, Clone, Debug)]
struct Match {
    sensor: usize,
    axes: Mat3,
    sync: f64,
    /// Factor of the focal length that was asked for; the focal length itself where none is known.
    focal: f64,
    score: f64,
}
/// Takes slow motion out of what is compared: cameras that travel move the picture slowly without turning.
fn quick(v: &mut [V3]) {
    const R: usize = 8;
    let n = v.len();
    let slow: Vec<V3> = (0..n)
        .map(|i| {
            let r = R.min(i).min(n - 1 - i);
            let w = &v[i - r..=i + r];
            std::array::from_fn(|c| w.iter().map(|x| x[c]).sum::<f64>() / w.len() as f64)
        })
        .collect();
    for (x, s) in v.iter_mut().zip(slow) {
        (0..3).for_each(|c| x[c] -= s[c])
    }
}
/// A roll moves the border by half of it.
const ROLL: f64 = 0.5;
fn compare(steps: &[Vec<Step>], sensor: &Sensor, sync: f64, focal: impl Fn(f64) -> f64, p: &[Vec<V3>]) -> ([[f64; 3]; 3], V3, V3) {
    let (mut c, mut gg, mut pp) = ([[0.0; 3]; 3], [0.0; 3], [0.0; 3]);
    for (run, p) in steps.iter().zip(p) {
        let mut g: Vec<V3> = run
            .iter()
            .map(|s| {
                let (a, b) = (sensor.at(s.from + sync), sensor.at(s.to + sync));
                std::array::from_fn(|k| b[k] - a[k])
            })
            .collect();
        quick(&mut g);
        for ((g, p), s) in g.iter().zip(p).zip(run) {
            let f = focal(s.from);
            // the picture in angles, so that one matrix serves both
            let q = [p[0] / f, p[1] / f, p[2] * ROLL];
            for a in 0..3 {
                pp[a] += q[a] * q[a];
                gg[a] += g[a] * g[a];
                for b in 0..3 {
                    c[a][b] += q[a] * g[b];
                }
            }
        }
    }
    (c, gg, pp)
}
/// Best agreement for a way the sensor lies: (factor of the focal length, share that is explained).
fn agree(m: &Mat3, (c, gg, pp): &([[f64; 3]; 3], V3, V3), free: bool) -> (f64, f64) {
    let mut s = [0.0; 3];
    let mut e = [0.0; 3];
    for a in 0..3 {
        for b in 0..3 {
            s[a] += c[a][b] * m.0[a * 3 + b];
            e[a] += gg[b] * m.0[a * 3 + b].abs();
        }
    }
    let (sxy, exy) = (s[0] + s[1], e[0] + e[1]);
    let k = if free { if exy > 0.0 && sxy > 0.0 { sxy / exy } else { 0.0 } } else { 1.0 };
    // the roll is compared in the same measure as the rest
    let all = pp[0] + pp[1] + pp[2];
    let left = (pp[0] + pp[1] - 2.0 * k * sxy + k * k * exy) + (pp[2] - 2.0 * ROLL * s[2] + ROLL * ROLL * e[2]);
    (k, 1.0 - left / all.max(1e-30))
}
struct Searched {
    best: Match,
    /// As the file says that the sensor lies.
    stated: Option<Match>,
}
fn search(steps: &[Vec<Step>], sensors: &[Sensor], focal: &dyn Fn(f64) -> f64, free: bool, stated: Option<Mat3>, reach: f64, coarse: f64, about: f64) -> Option<Searched> {
    let p: Vec<Vec<V3>> = steps.iter().map(|r| { let mut v: Vec<V3> = r.iter().map(|s| s.p).collect(); quick(&mut v); v }).collect();
    let (ways, wrong) = (lies(false), lies(true));
    let (mut best, mut own, mut mirror): (Option<Match>, Option<Match>, Option<Match>) = (None, None, None);
    let keep = |o: &mut Option<Match>, m: Match| if o.is_none_or(|b| m.score > b.score) { *o = Some(m) };
    let look = |sync: f64, best: &mut Option<Match>, own: &mut Option<Match>, mirror: &mut Option<Match>| {
        for (i, s) in sensors.iter().enumerate() {
            let sums = compare(steps, s, sync, focal, &p);
            for m in &ways {
                let (k, score) = agree(m, &sums, free);
                keep(best, Match { sensor: i, axes: *m, sync, focal: k, score })
            }
            for m in &wrong {
                let (k, score) = agree(m, &sums, free);
                keep(mirror, Match { sensor: i, axes: *m, sync, focal: k, score })
            }
            if let Some(m) = &stated {
                let (k, score) = agree(m, &sums, free);
                keep(own, Match { sensor: i, axes: *m, sync, focal: k, score })
            }
        }
    };
    let n = (reach / coarse).ceil() as i64;
    (-n..=n).for_each(|i| look(about + i as f64 * coarse, &mut best, &mut own, &mut mirror));
    // (a delay that a person says is taken as it is)
    for centre in [best, own, mirror].into_iter().flatten().filter(|_| reach > 0.0) {
        for i in -20..=20 {
            look(centre.sync + i as f64 * coarse / 20.0, &mut best, &mut own, &mut mirror)
        }
    }
    // (they fit nearly as well where little turns; a log that is mirrored fits far better so)
    if let (Some(b), Some(m)) = (best, mirror) && m.score > 0.9 && 1.0 - m.score < (1.0 - b.score) * 0.4 {
        (best, own) = (Some(m), None)
    }
    best.map(|best| Searched { best, stated: own })
}

/// Stretches of the range in which the camera shakes most, (first, last) of the range's frames.
fn stretches(rec: &Recorded, s: &Sensor, mid: f64, fps: f64) -> Vec<(usize, usize)> {
    let n = rec.times.len();
    let len = ((fps * 1.6).round() as usize).clamp(24, 96);
    if n <= len * 3 {
        return vec![(0, n - 1)];
    }
    let shake = |a: usize| -> f64 {
        let mut v: Vec<V3> = (a..a + len - 1)
            .map(|i| {
                let (x, y) = (s.at(rec.times[i] + mid), s.at(rec.times[i + 1] + mid));
                std::array::from_fn(|k| y[k] - x[k])
            })
            .collect();
        quick(&mut v);
        // a whip is blurred away in the picture
        v.iter().map(|v| v.iter().map(|x| x * x).sum::<f64>().min(4e-4)).sum()
    };
    let mut all: Vec<(f64, usize)> = (0..n / len).map(|k| (shake(k * len), k * len)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut v: Vec<(usize, usize)> = all.iter().take(3).map(|x| (x.1, x.1 + len - 1)).collect();
    v.sort();
    v
}
/// The picture moves at least so much (heights a frame, or half a radian of roll) before anything is concluded from it: a third of a pixel of 1080 lines.
const ENOUGH: f64 = 3e-4;
/// Share of the picture's motion that its readings have to explain.
const AGREE: f64 = 0.6;

/// How the camera turned from the frame before to each frame of a hole in its readings, and to the first one after it, by the pictures. None: it is read, or there is no
/// picture before or after to go by (then nothing is made up).
fn holes(src: &Arc<dyn VideoSource>, rec: &Recorded, covered: &[bool], focal: &[f32], ctl: &Ctl) -> Result<Vec<Option<V3>>> {
    let n = covered.len();
    let mut out = vec![None; n];
    let mut i = 0;
    while i < n {
        if covered[i] {
            i += 1;
            continue;
        }
        let end = (i..n).find(|k| covered[*k]).unwrap_or(n);
        if i > 0 && end < n {
            let o = CameraOptions { model: Model::Perspective, size: 960, features: 180, readout: Readout::Off, depth: false };
            let path = crate::camera::analyze(src, rec.first + i as i64 - 1, rec.first + end as i64, &o, &Ctl { progress: &|_| {}, cancelled: ctl.cancelled })?;
            let part: Vec<V3> = path.motion.iter().skip(1).take_while(|m| !m.cut && m.confidence >= 0.3).enumerate().map(|(k, m)| axis_of(&unseen(&m.m, focal[i + k] as f64))).collect();
            // (a cut in it, or nothing to follow: what was there before stands still through it)
            if part.len() == end - i + 1 {
                part.into_iter().enumerate().for_each(|(k, v)| out[i + k] = Some(v))
            }
        }
        i = end + 1
    }
    Ok(out)
}

/// The path of the camera through frames `first..=last` as it was recorded.
pub fn measure(src: &Arc<dyn VideoSource>, rec: &Recorded, given: &Given, ctl: &Ctl) -> Result<(CameraPath, Gyro)> {
    let t = &rec.turning;
    let info = src.info();
    let (n, fps) = (rec.times.len(), info.rate.fps().max(1.0));
    let aspect = info.width.max(1) as f64 / info.height.max(1) as f64;
    let sensors = sensors(t);
    ensure!(!sensors.is_empty(), "the {} data has too few readings", t.from);
    // the picture was turned after it was recorded, and what is wide is high now
    let quarter = info.rotation.rem_euclid(360) / 90;
    let upright = matrix(turn([0.0, 0.0, quarter as f64 * std::f64::consts::FRAC_PI_2]));
    let stated = t.axes.map(|a| upright.mul(&Mat3(std::array::from_fn(|i| a[i / 3][i % 3]))));
    let side = if quarter % 2 == 1 { aspect } else { 1.0 };
    // the focal lengths are those of heights of the picture as it was recorded
    let file = |at: f64| -> Option<f64> {
        let i = t.focal.partition_point(|f| f.0 <= at);
        t.focal.get(i.max(1) - 1).map(|f| f.1 * side)
    };
    let known = given.focal.is_some() || !t.focal.is_empty();
    let focal = |at: f64| given.focal.or_else(|| file(at)).unwrap_or(1.0);
    let mid = t.middle;
    let (reach, coarse) = if t.same_clock { (0.15, 0.002) } else { (4.0, 0.004) };
    let covers = |sync: f64, s: &Sensor| -> Result<()> {
        let covered = rec.times.iter().filter(|t| s.covers(**t + mid + sync)).count();
        ensure!(covered * 5 >= n * 4, "the {} data covers {covered} of {n} frames; nothing is made up for the others", t.from);
        Ok(())
    };
    if t.same_clock {
        covers(given.sync.unwrap_or(0.0), &sensors[0])?
    }

    // ------------------------------------------------ what the pictures do
    let parts = stretches(rec, &sensors[0], mid, fps);
    let total: usize = parts.iter().map(|p| p.1 - p.0 + 1).sum();
    let look = matches!(given.readout, Readout::Measure) && t.readout.is_none() && quarter == 0;
    // (the middle of the picture moves by the focal length; off it perspective adds to that, so it has to be told apart)
    let o = CameraOptions { model: Model::Perspective, size: 960, features: 180, readout: if look { Readout::Measure } else { Readout::Off }, depth: false };
    let (mut steps, mut seen_readout, mut done) = (vec![], vec![], 0);
    for (a, b) in &parts {
        let share = |x: f64| (ctl.progress)((done as f64 + x * (b - a + 1) as f64) / total as f64 * 0.9);
        let path = crate::camera::analyze(src, rec.first + *a as i64, rec.first + *b as i64, &o, &Ctl { progress: &share, cancelled: ctl.cancelled })?;
        done += b - a + 1;
        if path.readout > 0.0 {
            seen_readout.push(path.readout / fps)
        }
        let mut run = vec![];
        for (i, m) in path.motion.iter().enumerate().skip(1) {
            if m.cut || m.confidence < 0.3 {
                steps.push(std::mem::take(&mut run));
                continue;
            }
            let Some(p) = Pose::from_matrix(&m.m, [0.0; 2]) else { continue };
            let (from, to) = (rec.times[a + i - 1] + mid, rec.times[a + i] + mid);
            if t.same_clock && !(sensors[0].covers(from) && sensors[0].covers(to)) {
                steps.push(std::mem::take(&mut run));
                continue;
            }
            run.push(Step { from, to, p: [p.pos[1], -p.pos[0], -p.rotation] });
        }
        steps.push(run)
    }
    steps.retain(|r| r.len() >= 6);
    let moves = {
        let (mut s, mut k) = (0.0, 0usize);
        for r in &steps {
            let mut v: Vec<V3> = r.iter().map(|s| s.p).collect();
            quick(&mut v);
            s += v.iter().map(|v| v[0] * v[0] + v[1] * v[1] + ROLL * ROLL * v[2] * v[2]).sum::<f64>();
            k += v.len()
        }
        (s / k.max(1) as f64).sqrt()
    };
    let readout = match given.readout {
        Readout::Off => 0.0,
        Readout::Known(r) => r / fps,
        Readout::Measure => t.readout.unwrap_or_else(|| {
            seen_readout.sort_by(f64::total_cmp);
            seen_readout.get(seen_readout.len() / 2).copied().unwrap_or(0.0)
        }),
    };
    // the times of rows are told apart by where the middle one is
    let says = moves >= ENOUGH && steps.iter().map(Vec::len).sum::<usize>() >= 12;
    let (found, agrees, focal_from) = if says {
        let (about, reach) = given.sync.map_or((0.0, reach), |s| (s, 0.0));
        let fixed = search(&steps, &sensors, &focal, !known, stated, reach, coarse, about).context("no readings to compare")?;
        // (a lens that is known to bend moves the border otherwise than the middle: its focal length is believed)
        let free = match known && given.focal.is_none() && t.lens.is_none() {
            true => search(&steps, &sensors, &focal, true, stated, reach, coarse, about),
            false => None,
        };
        // as the file says, unless the picture says otherwise
        let pick = |s: &Searched| s.stated.filter(|m| m.score >= s.best.score - 0.05 || m.score > 0.9).unwrap_or(s.best);
        let a = pick(&fixed);
        match free.as_ref().map(pick) {
            Some(b) if b.score > a.score + 0.05 && b.score > 0.8 && (0.2..5.0).contains(&b.focal) => (b, Some(b.score as f32), FocalFrom::Picture),
            _ => (a, Some(a.score as f32), if given.focal.is_some() { FocalFrom::Given } else if known { FocalFrom::File } else { FocalFrom::Picture }),
        }
    } else {
        ensure!(known, "the picture stands too still to find the focal length in, and the {} data does not say it; give focal", t.from);
        let axes = stated.with_context(|| format!("the picture stands too still to see how the sensor lies in the camera, and the {} data does not say it", t.from))?;
        ensure!(t.same_clock || given.sync.is_some(), "the picture stands too still to find which readings are those of a frame; give sync");
        (Match { sensor: 0, axes, sync: given.sync.unwrap_or(0.0), focal: 1.0, score: 0.0 }, None, if given.focal.is_some() { FocalFrom::Given } else { FocalFrom::File })
    };
    if let Some(a) = agrees {
        ensure!(
            a as f64 >= AGREE,
            "the picture moves otherwise than its {} readings say ({:.0} % agree): the camera steadied it itself, or they are not its readings. mode=similarity looks at the picture alone",
            t.from,
            (a * 100.0).max(0.0)
        )
    }
    let focal = |at: f64| if known { focal(at) * found.focal } else { found.focal };

    // ------------------------------------------------ the path
    let s = &sensors[found.sensor];
    let spin = |w: V3| found.axes.apply(w);
    // turn of the camera at every reading
    let mut q = [1.0, 0.0, 0.0, 0.0];
    let mut turns: Vec<Quat> = Vec::with_capacity(s.t.len());
    for i in 0..s.t.len() {
        if i > 0 {
            let d = s.t[i] - s.t[i - 1];
            let w = spin(std::array::from_fn(|c| -(s.w[i][c] + s.w[i - 1][c]) * 0.5 * d));
            q = unit(times(turn(w), q));
        }
        turns.push(q)
    }
    let at = |t: f64| -> Quat {
        let i = s.t.partition_point(|x| *x <= t).clamp(1, s.t.len() - 1);
        let (a, b) = (s.t[i - 1], s.t[i]);
        let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
        let d = b - a;
        let w = spin(std::array::from_fn(|c| -d * (s.w[i - 1][c] * k + (s.w[i][c] - s.w[i - 1][c]) * k * k * 0.5)));
        times(turn(w), turns[i - 1])
    };
    let late = match quarter { 1 | 2 => -readout, _ => readout };
    let middle = |i: usize| rec.times[i] + mid + found.sync;
    covers(found.sync, s)?;
    let mut g = Gyro {
        from: t.from.into(),
        sync: found.sync,
        agrees,
        focal_from,
        as_said: stated.is_some_and(|s| s.0.iter().zip(found.axes.0).all(|(a, b)| (a - b).abs() < 1e-6)),
        lens: t.lens,
        across: quarter % 2 == 1 && readout != 0.0,
        focal: (0..n).map(|i| focal(rec.times[i]) as f32).collect(),
        turns: vec![],
        rows: vec![],
    };
    let mut motion = vec![];
    // where readings are missing the pictures say how it turned, and what was read goes on from there
    let turned = holes(src, rec, &(0..n).map(|i| s.covers(middle(i))).collect::<Vec<_>>(), &g.focal, ctl)?;
    let (mut on, mut was) = ([1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]);
    for i in 0..n {
        let read = at(middle(i));
        let m = match turned[i] {
            Some(v) => times(turn(v), was),
            None => times(read, on),
        };
        if turned[i].is_some() && s.covers(middle(i)) {
            on = times(back(read), m)
        }
        was = m;
        let row = |k: usize| {
            let t = late * (k as f64 / (ROWS - 1) as f64 - 0.5);
            match turned[i].filter(|_| !s.covers(middle(i))) {
                Some(v) => {
                    let next = turned.get(i + 1).copied().flatten().unwrap_or(v);
                    let d = (rec.times[i] - rec.times[i.max(1) - 1]).max(1e-3);
                    std::array::from_fn(|c| ((v[c] + next[c]) * 0.5 * t / d) as f32)
                }
                None => axis(times(at(middle(i) + t), back(read))).map(|v| v as f32),
            }
        };
        g.turns.push(m.map(|v| v as f32));
        g.rows.push(std::array::from_fn(row));
        let ok = s.covers(middle(i)) || turned[i].is_some();
        let last = g.turns.get(i.wrapping_sub(1)).map(|q| unit(q.map(|v| v as f64)));
        let m = match last {
            Some(l) => seen(&matrix(times(m, back(l))), g.focal[i - 1] as f64, g.focal[i] as f64),
            None => Mat3::ID,
        };
        motion.push(Motion { m, confidence: if ok { 1.0 } else { 0.0 }, cut: false, sigma: 0.0, depth: None });
    }
    (ctl.progress)(1.0);
    Ok((CameraPath { first: rec.first, aspect, model: Model::Gyro, readout: if readout != 0.0 { (readout.abs() * fps).min(1.0) } else { 0.0 }, motion }, g))
}
