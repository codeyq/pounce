//! Film that a scanner saw with its edges: the holes along them, how the film moved from one frame of the scan to the next (which `stabilize`
//! takes out), and the sound of its optical track.
//!
//! The light of the scanner comes through the holes unhindered: they are the brightest of a scan, in a row of equal openings at one or both
//! edges. Upright film runs downward: the next frame of the film is below this one, and what the track says later lies lower.
use crate::camera::{CameraPath, Model, Motion};
use crate::frames::*;
use crate::geom::*;
use crate::image::Gray;
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

/// Longest side of the pictures that are measured.
pub const SIZE: u32 = 2048;
/// Frames of the film by which the sound of an optical track lies ahead of its picture: 35 mm (SMPTE 40, two rows of holes) and 16 mm (one row).
pub const ADVANCE_35: i64 = 21;
pub const ADVANCE_16: i64 = 26;

/// A row of holes along one edge of the film, in pixels of the picture it was found in.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Left and right side of the holes.
    pub x: [f64; 2],
    /// Upper and lower edges of the holes, top to bottom (of a hole that the picture cuts, the one edge that is in it).
    pub tops: Vec<f64>,
    pub bottoms: Vec<f64>,
}
impl Row {
    pub fn middle(&self) -> f64 {
        (self.x[0] + self.x[1]) / 2.0
    }
    /// From one hole to the next.
    pub fn pitch(&self) -> Option<f64> {
        median(self.tops.windows(2).map(|w| w[1] - w[0]).chain(self.bottoms.windows(2).map(|w| w[1] - w[0])).collect())
    }
}
/// The holes of one picture of a scan.
#[derive(Clone, Debug, PartialEq)]
pub struct Holes {
    pub w: usize,
    pub h: usize,
    /// Left to right: one row (16 mm, 8 mm) or two (35 mm).
    pub rows: Vec<Row>,
}
impl Holes {
    pub fn pitch(&self) -> Option<f64> {
        median(self.rows.iter().filter_map(Row::pitch).collect())
    }
    /// Where the film lies in this picture against where it lay in `before`, pixels to the right and down. Edges further apart than half the
    /// distance of two holes are not one edge.
    pub fn moved_from(&self, before: &Holes) -> Option<[f64; 2]> {
        let reach = before.pitch().or(self.pitch()).unwrap_or(self.h as f64 * 0.5) * 0.5;
        let nearest = |v: &[f64], y: f64| v.iter().copied().min_by(|a, b| (a - y).abs().total_cmp(&(b - y).abs()));
        let (mut dx, mut dy) = (vec![], vec![]);
        for r in &self.rows {
            let Some(b) = before.rows.iter().min_by(|a, b| (a.middle() - r.middle()).abs().total_cmp(&(b.middle() - r.middle()).abs())) else { continue };
            if (b.middle() - r.middle()).abs() > (b.x[1] - b.x[0]).max(2.0) {
                continue;
            }
            dx.push(r.middle() - b.middle());
            for (now, was) in [(&r.tops, &b.tops), (&r.bottoms, &b.bottoms)] {
                for y in now {
                    if let Some(z) = nearest(was, *y).filter(|z| (y - z).abs() < reach) {
                        dy.push(y - z)
                    }
                }
            }
        }
        Some([median(dx)?, median(dy)?])
    }
}
fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}
/// Value at a share of a sorted list.
fn share(s: &[f32], q: f64) -> f32 {
    s[((s.len() - 1) as f64 * q).round() as usize]
}
/// Where a profile crosses `mid`; upward crossings and downward ones. Pixel i covers [i, i + 1).
fn crossings(p: &[f32], mid: f32) -> (Vec<f64>, Vec<f64>) {
    let (mut up, mut down) = (vec![], vec![]);
    for i in 1..p.len() {
        let (a, b) = (p[i - 1], p[i]);
        let at = || (i - 1) as f64 + 0.5 + ((mid - a) / (b - a)) as f64;
        if a < mid && b >= mid {
            up.push(edge(p, at(), true))
        } else if a >= mid && b < mid {
            down.push(edge(p, at(), false))
        }
    }
    (up, down)
}
/// Pixels on either side of an edge that its blur may reach.
const BLUR: usize = 2;
/// Where an edge near `near` lies: the light of the pixels around it, as far as it is above the dark side, adds up to the part of them that is
/// on the light side (true of any blur that is even about the edge, and of pixels that are the mean of their area).
fn edge(p: &[f32], near: f64, rising: bool) -> f64 {
    let k = near.floor() as i64;
    let (a, b) = (k - BLUR as i64, k + BLUR as i64 + 1);
    if a < 0 || b > p.len() as i64 {
        return near;
    }
    let (a, b) = (a as usize, b as usize);
    let (lo, hi) = if rising { (p[a], p[b - 1]) } else { (p[b - 1], p[a]) };
    if hi - lo < 1e-3 {
        return near;
    }
    let lit: f64 = p[a..b].iter().map(|v| ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f64).sum();
    let x = if rising { b as f64 - lit } else { a as f64 + lit };
    // (where something else lies within the blur, the crossing itself)
    if (x - near).abs() <= 1.0 { x } else { near }
}

/// The holes of a picture of a scan, if it shows any.
pub fn find(g: &Gray) -> Option<Holes> {
    let (w, h) = (g.w, g.h);
    if w < 64 || h < 64 {
        return None;
    }
    let v = |x: usize, y: usize| g.px[y * w + x] as f32 / 65535.0;
    let mut s: Vec<f32> = g.px.iter().step_by(7).map(|p| *p as f32 / 65535.0).collect();
    s.sort_by(f32::total_cmp);
    let (lo, hi) = (share(&s, 0.05), share(&s, 0.998));
    if hi - lo < 0.1 {
        return None;
    }
    let cut = lo + 0.8 * (hi - lo);
    // columns through holes: openings of one length, at even distances, that are not most of the column
    let column = |x: usize| -> bool {
        let mut runs: Vec<(usize, usize)> = vec![];
        let mut start = None;
        for y in 0..=h {
            let lit = y < h && v(x, y) >= cut;
            match (lit, start) {
                (true, None) => start = Some(y),
                (false, Some(a)) => {
                    runs.push((a, y));
                    start = None
                }
                _ => {}
            }
        }
        let lit: usize = runs.iter().map(|r| r.1 - r.0).sum();
        let whole: Vec<f64> = runs.iter().filter(|r| r.0 > 0 && r.1 < h).map(|r| (r.1 - r.0) as f64).collect();
        if whole.is_empty() || runs.len() > 16 || lit as f64 > 0.6 * h as f64 {
            return false;
        }
        let even = |d: &[f64]| {
            let m = d.iter().sum::<f64>() / d.len() as f64;
            d.iter().all(|x| (x - m).abs() <= 0.15 * m + 1.0)
        };
        let starts: Vec<f64> = runs.iter().filter(|r| r.0 > 0).map(|r| r.0 as f64).collect();
        let gaps: Vec<f64> = starts.windows(2).map(|w| w[1] - w[0]).collect();
        whole.iter().all(|l| *l >= 0.02 * h as f64 && *l <= 0.45 * h as f64) && even(&whole) && (gaps.is_empty() || even(&gaps))
    };
    let mut bands: Vec<[usize; 2]> = vec![];
    for x in (0..w).filter(|x| *x < w * 3 / 10 || *x >= w * 7 / 10) {
        if !column(x) {
            continue;
        }
        match bands.last_mut() {
            Some(b) if x <= b[1] + 2 => b[1] = x,
            _ => bands.push([x, x]),
        }
    }
    let wide = |b: &[usize; 2]| b[1] - b[0] + 1;
    let least = (w as f64 * 0.006).max(3.0) as usize;
    let mut rows = vec![];
    for side in [0..w / 2, w / 2..w] {
        let Some(b) = bands.iter().filter(|b| side.contains(&b[0]) && wide(b) >= least).max_by_key(|b| wide(b)) else { continue };
        if let Some(r) = row(g, *b) {
            rows.push(r)
        }
    }
    (!rows.is_empty()).then_some(Holes { w, h, rows })
}
/// The edges of the holes of a band of columns.
fn row(g: &Gray, b: [usize; 2]) -> Option<Row> {
    let (w, h) = (g.w, g.h);
    let v = |x: usize, y: usize| g.px[y * w + x] as f32 / 65535.0;
    let q = (b[1] - b[0]) / 4;
    let (c0, c1) = (b[0] + q, b[1] - q);
    let p: Vec<f32> = (0..h).map(|y| (c0..=c1).map(|x| v(x, y)).sum::<f32>() / (c1 - c0 + 1) as f32).collect();
    let mut s = p.clone();
    s.sort_by(f32::total_cmp);
    let (lo, hi) = (share(&s, 0.1), share(&s, 0.9));
    if hi - lo < 0.05 {
        return None;
    }
    let (tops, bottoms) = crossings(&p, (lo + hi) / 2.0);
    if tops.is_empty() && bottoms.is_empty() {
        return None;
    }
    // the sides, measured on the middle half of each whole hole
    let mut inside: Vec<usize> = vec![];
    for t in &tops {
        if let Some(e) = bottoms.iter().find(|e| *e > t) {
            let m = (e - t) / 4.0;
            inside.extend(((t + m).ceil() as usize)..((e - m).floor() as usize).min(h))
        }
    }
    if inside.is_empty() {
        inside = (0..h).filter(|y| p[*y] >= (lo + hi) / 2.0).collect();
    }
    let reach = b[1] - b[0] + 1;
    let (x0, x1) = (b[0].saturating_sub(reach), (b[1] + reach).min(w - 1));
    let across: Vec<f32> = (x0..=x1).map(|x| inside.iter().map(|y| v(x, *y)).sum::<f32>() / inside.len() as f32).collect();
    let (a, z) = across.iter().fold((f32::MAX, f32::MIN), |r, x| (r.0.min(*x), r.1.max(*x)));
    let (up, down) = crossings(&across, (a + z) / 2.0);
    // the edges of this band, not light things beside it
    let near = |v: &[f64], to: f64| v.iter().map(|u| x0 as f64 + u).min_by(|p, q| (p - to).abs().total_cmp(&(q - to).abs()));
    let (l, r) = (near(&up, b[0] as f64)?, near(&down, (b[1] + 1) as f64)?);
    (r > l).then(|| Row { x: [l, r], tops, bottoms })
}

/// How the film moved from frame to frame of a scan, measured one picture after the other.
#[derive(Default)]
pub struct Steady {
    before: Option<Holes>,
    motion: Vec<Motion>,
    size: [f64; 2],
    found: usize,
}
impl Steady {
    /// The next picture; None: there is none (damaged).
    pub fn push(&mut self, g: Option<&Gray>) {
        let holes = g.and_then(find);
        if let Some(g) = g {
            self.size = [g.w as f64, g.h as f64]
        }
        let d = match (&self.before, &holes) {
            (Some(b), Some(n)) => n.moved_from(b).map(|d| (d, n.h as f64)),
            _ => None,
        };
        let first = self.motion.is_empty();
        self.motion.push(match d {
            Some((d, h)) => Motion { m: translation([d[0] / h, d[1] / h]), confidence: 1.0, cut: false, sigma: 0.0, depth: None },
            // (nothing is known of a frame without holes; the motion to the next one that has some lands there)
            None => Motion { m: Mat3::ID, confidence: if first { 1.0 } else { 0.0 }, cut: false, sigma: 0.0, depth: None },
        });
        if let Some(n) = holes {
            self.found += 1;
            self.before = Some(n)
        }
    }
    /// The path that `stabilize` holds still: shifts alone, in heights of the picture.
    pub fn finish(self, first: i64) -> Result<CameraPath> {
        ensure!(
            self.found > 0,
            "no perforation holes were found: the scan has to show the holes along the edge of the film (scanned with overscan)"
        );
        Ok(CameraPath { first, aspect: self.size[0] / self.size[1].max(1.0), model: Model::Translation, readout: 0.0, motion: self.motion })
    }
}
/// The path of the film through frames `first..=last` of a scan.
pub fn measure(src: &Arc<dyn VideoSource>, first: i64, last: i64, ctl: &Ctl) -> Result<CameraPath> {
    let mut s = Steady::default();
    read_all(src, Order::new(first, last), &Want::luma(SIZE, 1), ctl, |f| {
        s.push(if f.concealed { None } else { f.luma.as_ref().map(|p| &p.levels[0]) });
        Ok(true)
    })?;
    s.finish(first)
}

/// Sound read off the optical track of a scan.
#[derive(Clone, Debug, Default)]
pub struct Sound {
    /// Samples per second: rows of the film that pass in a second.
    pub rate: f64,
    /// From the first row of the first frame on; 0 = as much light as dark.
    pub samples: Vec<f32>,
    /// Where the track lies in the first frame, shares of the width.
    pub track: [f64; 2],
    /// Rows of the picture from one frame of the film to the next.
    pub pitch: f64,
    /// Rows of holes: 2 on 35 mm, 1 on 16 mm.
    pub rows: usize,
    /// Frames in which no holes were found: they are read where the frame before them lay.
    pub unsteady: usize,
}
/// The optical track of a scan, read one picture after the other.
pub struct Track {
    given: Option<[f64; 2]>,
    /// In pixels of the first picture.
    at: Option<[f64; 2]>,
    before: Option<Holes>,
    /// Where the film lies against the first picture.
    pos: [f64; 2],
    /// Each picture: where the film lay, and the light of each row of the track.
    frames: Vec<(f64, Vec<f32>)>,
    pitches: Vec<f64>,
    rows: usize,
    unsteady: usize,
    h: usize,
    /// Light of the pixels of the track, 256 steps.
    light: Vec<u64>,
}
impl Track {
    /// `given`: where the track lies, shares of the width; None: where a track of variable area is found.
    pub fn new(given: Option<[f64; 2]>) -> Track {
        Track { given, at: None, before: None, pos: [0.0; 2], frames: vec![], pitches: vec![], rows: 0, unsteady: 0, h: 0, light: vec![0; 256] }
    }
    pub fn push(&mut self, g: &Gray) -> Result<()> {
        let holes = find(g);
        match (&self.before, &holes) {
            (Some(b), Some(n)) => match n.moved_from(b) {
                Some(d) => (self.pos[0], self.pos[1]) = (self.pos[0] + d[0], self.pos[1] + d[1]),
                None => self.unsteady += 1,
            },
            (_, None) => self.unsteady += 1,
            (None, Some(_)) => {}
        }
        if let Some(n) = &holes {
            self.pitches.extend(n.pitch());
            self.rows = self.rows.max(n.rows.len());
        }
        if self.at.is_none() {
            self.h = g.h;
            self.at = Some(match self.given {
                Some(t) => [t[0] * g.w as f64, t[1] * g.w as f64],
                None => holes.as_ref().and_then(|n| found_track(g, n)).context(
                    "no optical track of variable area was found beside the holes: say where it lies (track: [left, right], shares of the width)",
                )?,
            });
        }
        ensure!(g.h == self.h, "the pictures of the scan are not all of one size");
        let t = self.at.context("track")?;
        let (a, b) = ((t[0] + self.pos[0]).clamp(0.0, g.w as f64), (t[1] + self.pos[0]).clamp(0.0, g.w as f64));
        ensure!(b - a >= 1.0, "the track lies outside the picture");
        let strip: Vec<f32> = (0..g.h).map(|y| row_mean(g, y, a, b)).collect();
        for y in (0..g.h).step_by(3) {
            for x in (a.ceil() as usize)..(b.floor() as usize) {
                self.light[(g.px[y * g.w + x] >> 8) as usize] += 1
            }
        }
        if holes.is_some() {
            self.before = holes
        }
        self.frames.push((self.pos[1], strip));
        Ok(())
    }
    /// The sound, `fps` frames of the film a second.
    pub fn finish(self, fps: f64, w: usize) -> Result<Sound> {
        ensure!(!self.frames.is_empty(), "no frames");
        let h = self.h as f64;
        let pitch = self.frame_pitch();
        let at = |n: usize, f: f64| -> f32 {
            let (y0, s) = &self.frames[n];
            let y = (f + y0 - n as f64 * pitch - 0.5).clamp(0.0, h - 1.0);
            let i = (y.floor() as usize).min(self.h - 2);
            let k = (y - i as f64) as f32;
            s[i] * (1.0 - k) + s[i + 1] * k
        };
        // rows of the film from one frame on to the next, read from the middle of each picture
        let mid = ((h - pitch) / 2.0).max(0.0) - self.frames.iter().map(|f| f.0).sum::<f64>() / self.frames.len() as f64;
        let n = (self.frames.len() as f64 * pitch).floor() as usize;
        let raw: Vec<f32> = (0..n)
            .map(|j| {
                let f = j as f64 + 0.5 + mid;
                let k = (((j as f64 + 0.5) / pitch) as usize).min(self.frames.len() - 1);
                at(k, f)
            })
            .collect();
        // dark and clear of the track itself: the share of it that lets light through is the sound
        let all: u64 = self.light.iter().sum();
        let level = |q: f64| {
            let mut c = 0;
            for (i, k) in self.light.iter().enumerate() {
                c += k;
                if c as f64 >= q * all as f64 {
                    return (i as f32 + 0.5) / 256.0;
                }
            }
            1.0
        };
        let (dark, clear) = (level(0.01), level(0.99));
        ensure!(clear - dark >= 0.05, "the track is one even grey: there is no sound on it, or it is not where it was looked for");
        let rate = pitch * fps;
        let mut samples: Vec<f32> = raw.iter().map(|s| ((s - dark) / (clear - dark)).clamp(0.0, 1.0) * 2.0).collect();
        // what the track lets through on average is no sound
        // (a high pass at 20 Hz, starting where the first 50 ms lie)
        let a = (1.0 / (1.0 + 2.0 * std::f64::consts::PI * 20.0 / rate)) as f32;
        let head = ((rate * 0.05) as usize + 1).min(samples.len());
        let (mut x0, mut y0) = (samples[..head].iter().sum::<f32>() / head as f32, 0.0f32);
        for s in samples.iter_mut() {
            let y = a * (y0 + *s - x0);
            (x0, y0) = (*s, y);
            *s = y.clamp(-1.0, 1.0)
        }
        let t = self.at.unwrap_or_default();
        Ok(Sound { rate, samples, track: [t[0] / w as f64, t[1] / w as f64], pitch, rows: self.rows, unsteady: self.unsteady })
    }
    /// Rows from one frame of the film to the next: a whole number of holes, the one at which pictures that follow each other agree where they
    /// show the same film; without that, as many holes as the picture holds whole.
    fn frame_pitch(&self) -> f64 {
        let h = self.h as f64;
        let Some(p) = median(self.pitches.clone()).filter(|p| *p > 2.0) else { return h };
        let most = ((h / p).floor() as usize).max(1);
        let pairs = self.frames.len().saturating_sub(1).min(48);
        let mismatch = |pitch: f64| -> Option<f64> {
            let (mut e, mut n) = (0.0, 0usize);
            for k in 0..pairs {
                let ((ya, a), (yb, b)) = (&self.frames[k], &self.frames[k + 1]);
                // film rows f: in picture k at f + ya - k pitch, in k + 1 at f + yb - (k + 1) pitch
                let lo = (k as f64 * pitch - ya).max((k + 1) as f64 * pitch - yb) + 2.0;
                let hi = (k as f64 * pitch - ya + h).min((k + 1) as f64 * pitch - yb + h) - 2.0;
                let mut f = lo.ceil();
                while f < hi {
                    let get = |s: &[f32], y: f64| {
                        let i = (y.floor().max(0.0) as usize).min(s.len() - 2);
                        let t = (y - i as f64).clamp(0.0, 1.0) as f32;
                        s[i] * (1.0 - t) + s[i + 1] * t
                    };
                    e += (get(a, f + ya - k as f64 * pitch) - get(b, f + yb - (k + 1) as f64 * pitch)).abs() as f64;
                    n += 1;
                    f += 1.0;
                }
            }
            (n >= 8 * pairs.max(1)).then(|| e / n as f64)
        };
        let tried: Vec<(usize, f64)> = (1..=most).filter_map(|k| Some((k, mismatch(k as f64 * p)?))).collect();
        let mut sorted = tried.clone();
        sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let k = match sorted.as_slice() {
            [best] => best.0,
            [best, next, ..] if best.1 < 0.7 * next.1 => best.0,
            _ => most,
        };
        k as f64 * p
    }
}
/// Mean light of a row between two places, with the parts of the pixels at both ends.
fn row_mean(g: &Gray, y: usize, a: f64, b: f64) -> f32 {
    let line = &g.px[y * g.w..(y + 1) * g.w];
    let (mut s, mut n) = (0.0f64, 0.0f64);
    let mut x = a.floor() as usize;
    while (x as f64) < b && x < g.w {
        let part = ((x + 1) as f64).min(b) - (x as f64).max(a);
        if part > 0.0 {
            s += part * line[x] as f64;
            n += part
        }
        x += 1
    }
    if n > 0.0 { (s / n / 65535.0) as f32 } else { 0.0 }
}
/// A track of variable area beside the holes: columns whose pixels are either dark or clear, and clear somewhere. On 35 mm it lies between the
/// holes of the left edge and the picture, on 16 mm at the edge without holes.
pub fn found_track(g: &Gray, holes: &Holes) -> Option<[f64; 2]> {
    let (w, h) = (g.w, g.h);
    let region = match holes.rows.as_slice() {
        [l, _, ..] => (l.x[1].ceil() as usize + 2)..(w * 45 / 100),
        [r] if r.middle() < w as f64 / 2.0 => (w * 55 / 100)..w,
        [_] => 0..(w * 45 / 100),
        [] => return None,
    };
    if region.is_empty() {
        return None;
    }
    let v = |x: usize, y: usize| g.px[y * w + x] as f32 / 65535.0;
    let mut s: Vec<f32> = region.clone().step_by(2).flat_map(|x| (0..h).step_by(3).map(move |y| (x, y))).map(|(x, y)| v(x, y)).collect();
    s.sort_by(f32::total_cmp);
    let (lo, hi) = (share(&s, 0.02), share(&s, 0.98));
    if hi - lo < 0.15 {
        return None;
    }
    let tol = 0.12 * (hi - lo);
    let two = |x: usize| {
        let (mut dark, mut clear) = (0usize, 0usize);
        for y in 0..h {
            let p = v(x, y);
            if (p - lo).abs() <= tol {
                dark += 1
            } else if (p - hi).abs() <= tol {
                clear += 1
            }
        }
        // (a pixel that an edge of the track goes through is grey: some are)
        (dark + clear) as f64 >= 0.7 * h as f64 && clear as f64 >= 0.05 * h as f64
    };
    let mut runs: Vec<[usize; 2]> = vec![];
    for x in region.filter(|x| two(*x)) {
        match runs.last_mut() {
            Some(r) if x <= r[1] + 2 => r[1] = x,
            _ => runs.push([x, x]),
        }
    }
    let r = runs.into_iter().max_by_key(|r| r[1] - r[0])?;
    (r[1] - r[0] + 1 >= (w as f64 * 0.006).max(3.0) as usize).then(|| [r[0] as f64, (r[1] + 1) as f64])
}
/// The sound of the optical track of frames `first..=last` of a scan.
pub fn sound(src: &Arc<dyn VideoSource>, first: i64, last: i64, track: Option<[f64; 2]>, ctl: &Ctl) -> Result<Sound> {
    let mut t = Track::new(track);
    let mut w = 0;
    read_all(src, Order::new(first, last), &Want::luma(SIZE, 1), ctl, |f| {
        if let Some(g) = f.luma.as_ref().map(|p| &p.levels[0]) {
            w = g.w;
            t.push(g)?
        }
        Ok(true)
    })?;
    t.finish(src.info().rate.fps(), w)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// A scan of film: holes along one or both edges, a picture, and a bilateral track of variable area that says `say(t)` (seconds since the
    /// first row). Frame `n` of the scan shows the film from row `n * pitch - over + jitter(n)` on, `h` rows. Pixels are the share of their area
    /// that is light, so edges lie where they are to a part of a pixel.
    pub(crate) struct Film {
        pub w: usize,
        pub h: usize,
        /// Rows from one hole to the next, holes in a frame.
        pub hole: f64,
        pub per_frame: usize,
        pub rows: usize,
        pub fps: f64,
        pub over: f64,
        pub track: [f64; 2],
        pub say: fn(f64) -> f64,
        pub jitter: fn(usize) -> [f64; 2],
    }
    impl Film {
        pub(crate) fn pitch(&self) -> f64 {
            self.hole * self.per_frame as f64
        }
        /// Left edges of the rows of holes, and how wide they are.
        fn holes(&self) -> (Vec<f64>, f64) {
            let w = self.w as f64;
            let hole_w = 0.05 * w;
            (if self.rows == 2 { vec![0.03 * w, w - 0.03 * w - hole_w] } else { vec![0.03 * w] }, hole_w)
        }
        /// Clear part of the track at row f of the film.
        fn clear(&self, f: f64) -> [f64; 2] {
            let [a, b] = self.track;
            let half = (b - a) / 2.0 * (0.5 + 0.45 * (self.say)(f / (self.pitch() * self.fps)));
            [(a + b) / 2.0 - half, (a + b) / 2.0 + half]
        }
        /// The picture: something with detail that changes from frame to frame.
        fn picture(&self, x: f64, f: f64) -> f64 {
            let k = (f / self.pitch()).floor();
            0.3 + 0.25 * ((x * 0.031 + k * 0.7).sin() * (f * 0.017).cos())
        }
        /// Pixel (x, y) of frame `n`: the area of each part of the film in it, exactly (the track's edges move within a row: 8 rows of it).
        fn pixel(&self, x: usize, y: usize, n: usize) -> f64 {
            let j = (self.jitter)(n);
            let f0 = n as f64 * self.pitch() - self.over + j[1] + y as f64;
            // a part [a, b) of the film, in pixels of the scan
            let across = |a: f64, b: f64| ((b + j[0]).min(x as f64 + 1.0) - (a + j[0]).max(x as f64)).max(0.0);
            let down = |a: f64, b: f64| (b.min(f0 + 1.0) - a.max(f0)).max(0.0);
            let (edges, hw) = self.holes();
            let margin = 0.01 * self.w as f64;
            let k0 = (f0 / self.hole).floor() as i64;
            let open: f64 = (k0 - 1..=k0 + 1).map(|k| down(k as f64 * self.hole, k as f64 * self.hole + 0.55 * self.hole)).sum();
            let hole: f64 = edges.iter().map(|e| across(*e, e + hw)).sum::<f64>() * open;
            let around: f64 = edges.iter().map(|e| across(e - margin, e + hw + margin)).sum();
            let [a, b] = self.track;
            let track = across(a, b);
            let sound = (0..8)
                .map(|i| {
                    let c = self.clear(f0 + (i as f64 + 0.5) / 8.0);
                    let lit = across(c[0], c[1]);
                    0.85 * lit + 0.08 * (track - lit)
                })
                .sum::<f64>()
                / 8.0;
            let rest = (1.0 - around - track).max(0.0);
            self.picture(x as f64 + 0.5 - j[0], f0 + 0.5) * rest + 0.1 * (around - hole) + hole + sound
        }
        pub(crate) fn frame(&self, n: usize) -> Gray {
            let px = (0..self.h).flat_map(|y| (0..self.w).map(move |x| (x, y))).map(|(x, y)| (self.pixel(x, y, n).clamp(0.0, 1.0) * 65535.0).round() as u16);
            Gray::new(self.w, self.h, px.collect())
        }
    }
    pub(crate) fn thirty_five() -> Film {
        Film { w: 320, h: 300, hole: 64.0, per_frame: 4, rows: 2, fps: 24.0, over: 22.0, track: [44.0, 56.0], say: |t| (2.0 * std::f64::consts::PI * 440.0 * t).sin() * 0.8, jitter: |n| [[0.0, 0.0], [0.7, -1.3], [-0.4, 2.1], [1.1, 0.4], [-0.9, -2.2], [0.3, 1.6]][n % 6] }
    }

    #[test]
    fn the_holes_of_a_scan_are_found_to_a_part_of_a_pixel() {
        let film = thirty_five();
        let g = film.frame(0);
        let holes = find(&g).expect("holes");
        assert_eq!(holes.rows.len(), 2, "35 mm has holes along both edges");
        let w = film.w as f64;
        let (l, r) = (&holes.rows[0], &holes.rows[1]);
        assert!((l.x[0] - 0.03 * w).abs() < 0.1 && (l.x[1] - 0.08 * w).abs() < 0.1, "left row at {:?}", l.x);
        assert!((r.x[1] - 0.97 * w).abs() < 0.1, "right row at {:?}", r.x);
        assert!((holes.pitch().unwrap() - film.hole).abs() < 0.05, "pitch {:?}", holes.pitch());
        // the first hole starts where the film does: the scan starts 22 rows before it
        let first = l.tops.first().unwrap();
        assert!((first - film.over).abs() < 0.05, "top edge at {first}");
    }

    #[test]
    fn a_picture_without_holes_has_none() {
        let g = Gray::new(200, 150, (0..200 * 150).map(|i| ((i * 7919 % 65536) as u16) / 2 + 9000).collect());
        assert!(find(&g).is_none());
        let flat = Gray::new(200, 150, vec![30000; 200 * 150]);
        assert!(find(&flat).is_none());
    }

    #[test]
    fn how_the_film_moved_between_frames_is_the_jitter_of_the_scan() {
        let film = thirty_five();
        let mut before: Option<Holes> = None;
        for n in 0..6 {
            let h = find(&film.frame(n)).unwrap();
            if let Some(b) = &before {
                let d = h.moved_from(b).unwrap();
                let (j0, j1) = ((film.jitter)(n - 1), (film.jitter)(n));
                // content moves against the window: the film lies lower when the window starts higher
                let want = [j1[0] - j0[0], -(j1[1] - j0[1])];
                assert!((d[0] - want[0]).abs() < 0.05 && (d[1] - want[1]).abs() < 0.05, "frame {n}: {d:?} for {want:?}");
            }
            before = Some(h);
        }
    }

    #[test]
    fn the_path_of_the_film_holds_the_holes_still() {
        let film = thirty_five();
        let mut s = Steady::default();
        for n in 0..6 {
            s.push(Some(&film.frame(n)));
        }
        s.push(None);
        let p = s.finish(10).unwrap();
        assert_eq!((p.first, p.motion.len(), p.model), (10, 7, Model::Translation));
        assert_eq!(p.motion[6].confidence, 0.0, "a frame without a picture is not known");
        // the shifts add up to where the film lies against the first frame
        let mut at = [0.0, 0.0];
        for (n, m) in p.motion.iter().enumerate().take(6).skip(1) {
            at = [at[0] + m.m.0[2] * film.h as f64, at[1] + m.m.0[5] * film.h as f64];
            let j = (film.jitter)(n);
            assert!((at[0] - j[0]).abs() < 0.1 && (at[1] + j[1]).abs() < 0.1, "frame {n} at {at:?}, jitter {j:?}");
        }
        assert!(Steady::default().finish(0).is_err(), "a scan without holes says so");
    }

    #[test]
    fn the_optical_track_is_found_and_sounds_as_it_was_written() {
        let film = thirty_five();
        let mut t = Track::new(None);
        let frames = 12;
        for n in 0..frames {
            t.push(&film.frame(n)).unwrap();
        }
        let s = t.finish(film.fps, film.w).unwrap();
        assert_eq!(s.rows, 2);
        // (the track is found as wide as it ever opened: 0.8 of the way, 44.84 to 55.16)
        assert!((s.track[0] * film.w as f64 - 44.84).abs() <= 1.0 && (s.track[1] * film.w as f64 - 55.16).abs() <= 1.0, "track at {:?}", s.track);
        assert!((s.pitch - film.pitch()).abs() < 0.2, "frame pitch {} for {}", s.pitch, film.pitch());
        assert!((s.rate - film.pitch() * film.fps).abs() < 5.0);
        // the tone that was written, where it was written (the rows are read from the middle of each picture, where the film lies on
        // average): compare with it after the high pass settled
        let start = (s.rate * 0.06) as usize;
        let jitter = (0..frames).map(|n| (film.jitter)(n)[1]).sum::<f64>() / frames as f64;
        let want: Vec<f64> = (0..s.samples.len())
            .map(|j| {
                let f = j as f64 + 0.5 + (film.h as f64 - s.pitch) / 2.0 + jitter - film.over;
                0.9 * (film.say)(f / (film.pitch() * film.fps))
            })
            .collect();
        let n = s.samples.len() - start;
        let (got, want) = (&s.samples[start..], &want[start..]);
        let dot = got.iter().zip(want).map(|(a, b)| *a as f64 * b).sum::<f64>();
        let (ga, wa) = (got.iter().map(|a| (*a as f64).powi(2)).sum::<f64>(), want.iter().map(|b| b * b).sum::<f64>());
        let like = dot / (ga * wa).sqrt();
        assert!(n > 1000 && like > 0.99, "the tone comes back alike to {like:.4} over {n} samples");
        // its level: as wide as the track opened, a little louder than it was written
        let level = (ga / wa).sqrt();
        assert!((0.9..1.3).contains(&level), "level {level:.3} of what was written");
    }

    #[test]
    fn a_track_that_is_said_is_read_there_and_a_scan_without_one_says_so() {
        let film = thirty_five();
        let mut t = Track::new(Some([44.0 / 320.0, 56.0 / 320.0]));
        for n in 0..4 {
            t.push(&film.frame(n)).unwrap();
        }
        assert!(t.finish(24.0, 320).is_ok());
        let blank = Film { track: [0.0, 0.0], ..thirty_five() };
        let e = Track::new(None).push(&blank.frame(0)).unwrap_err().to_string();
        assert!(e.contains("track: [left, right]"), "{e}");
    }
}
