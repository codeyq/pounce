//! Stabilization: measured camera motion -> a smooth virtual camera -> one transform per frame for the renderer.
//!
//! # Contract for the renderer
//!
//! `Stabilization::transform(frame, strength, zoom)` maps a point of the **stabilized** picture to the point of the **source** picture shown there:
//! `[x, y, w] = M * [u, v, 1]`, source position `(x / w, y / w)`. Both are normalized (0..1, origin top left, y down) coordinates of the upright,
//! display-oriented source picture, so `M` is inserted between the layer geometry and the sampler: `inv' = M * inv`.
//! * `frame` is the index of the source frame that is sampled (`VideoFrame::index`); blended retiming uses each frame's own matrix.
//! * `strength` 0..1 is `stab_strength / 100`; 0 gives the identity.
//! * `zoom` is `stab_zoom`: 0 = automatic (the smallest zoom of the shot that never shows a border), otherwise the zoom factor itself.
//!   Positions outside 0..1 lie outside the source and are transparent; they occur only with an explicit zoom below `auto_zoom`.
//! * A recorded path (`gyro`) that has to look through a lens, or whose rows are columns, is drawn by `lens` and the turns of `rows` instead.
//! * When `rolling_shutter()` is true, `rows(frame, strength, zoom, n)` gives one matrix per source row `k / (n - 1)`: evaluate the middle matrix,
//!   interpolate linearly between the two matrices around the resulting row, evaluate once more.
use crate::camera::*;
use crate::frames::Ctl;
use crate::geom::*;
use crate::gyro::{self, Gyro};
use crate::path::*;
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

mod solve;
mod store;
pub use store::{Look, find, forget, look, when_ready};

#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// A path made of stills, even moves and gentle accelerations, as smooth as the crop allows.
    #[default]
    Cinematic,
    /// The original path with everything faster than about `seconds` removed.
    Gaussian { seconds: f64 },
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoomMode {
    /// One zoom per shot.
    #[default]
    Static,
    /// As much as needed at each moment, changing slowly.
    Adaptive,
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub model: Model,
    pub method: Method,
    /// Hold the camera still wherever the crop allows it.
    pub lock: bool,
    /// Largest crop, as a zoom factor.
    pub max_zoom: f64,
    pub zoom: ZoomMode,
    /// Straighten rolling shutter when the analysis knows the readout time.
    pub rolling_shutter: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            model: Model::Similarity,
            method: Method::Cinematic,
            lock: false,
            max_zoom: 1.2,
            zoom: ZoomMode::Static,
            rolling_shutter: true,
        }
    }
}
impl From<&pn_model::Stabilize> for Settings {
    fn from(s: &pn_model::Stabilize) -> Settings {
        Settings {
            model: s.model.into(),
            method: if s.smooth > 0.0 { Method::Gaussian { seconds: s.smooth } } else { Method::Cinematic },
            lock: s.lock,
            max_zoom: s.max_zoom,
            zoom: if s.adaptive { ZoomMode::Adaptive } else { ZoomMode::Static },
            rolling_shutter: s.rolling_shutter,
        }
    }
}
impl Settings {
    /// The camera moves the same way: only how far the picture is enlarged and the rows are straightened may differ.
    pub fn moves_like(&self, o: &Settings) -> bool {
        (self.model, self.method, self.lock, self.max_zoom) == (o.model, o.method, o.lock, o.max_zoom)
    }
    pub fn check(&self) -> Result<()> {
        ensure!((1.01..=3.0).contains(&self.max_zoom), "max_zoom {} is outside 1.01..3", self.max_zoom);
        if let Method::Gaussian { seconds } = self.method {
            ensure!((0.02..=10.0).contains(&seconds), "smoothing {seconds} s is outside 0.02..10");
        }
        Ok(())
    }
}

/// A finished analysis with the solved virtual camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Stabilization {
    /// `MediaInfo::fingerprint` of the media this belongs to.
    pub fingerprint: u64,
    pub stream: u32,
    pub rate: FrameRate,
    pub path: Arc<CameraPath>,
    /// What a recorded path has beside it.
    pub gyro: Option<Arc<Gyro>>,
    settings: Settings,
    /// Stabilized -> source at full strength without zoom, centered coordinates.
    pull: Arc<Vec<Mat3>>,
    /// Per shot: what the crop of `max_zoom` did not hold of what was asked.
    held: Arc<Vec<Held>>,
    zooms: Zooms,
}
/// What a shot was given up so that the crop of `max_zoom` holds its virtual camera in every frame. Where it does not hold all of it, the crop follows where
/// the camera is more, smoothly; scale and roll are never cut back frame by frame (a share of them that changed from frame to frame would zoom and roll the
/// picture by itself, slower than shake: it breathes), but by one share for the whole shot where they alone do not fit.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Held {
    /// Least share of the shift that is kept, in the frame where it is least.
    pub shifts: f64,
    /// Share of the correction of scale and roll (of turns, for a recorded path) that is kept, the same in every frame of the shot.
    pub turns: f64,
}
impl Default for Held {
    fn default() -> Held {
        Held { shifts: 1.0, turns: 1.0 }
    }
}
impl Held {
    pub fn nothing(&self) -> bool {
        self.shifts >= 0.9995 && self.turns >= 0.9995
    }
    /// The least of two.
    fn least(&self, o: &Held) -> Held {
        Held { shifts: self.shifts.min(o.shifts), turns: self.turns.min(o.turns) }
    }
}
/// Automatic zoom of every frame, per strength step; filled on first use.
#[derive(Clone, Default)]
struct Zooms(Arc<Mutex<BTreeMap<usize, Arc<Vec<f64>>>>>);
impl PartialEq for Zooms {
    fn eq(&self, _: &Zooms) -> bool {
        true
    }
}
impl std::fmt::Debug for Zooms {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Zooms")
    }
}
/// Strength steps of the automatic zoom. The needed zoom grows with the strength and is convex in it, so the straight line between two steps never
/// shows a border.
const STEPS: usize = 32;

impl Stabilization {
    pub fn new(fingerprint: u64, stream: u32, rate: FrameRate, path: CameraPath, settings: Settings) -> Result<Stabilization> {
        Stabilization::recorded(fingerprint, stream, rate, path, None, settings)
    }
    /// With what a recorded path has beside it.
    pub fn recorded(fingerprint: u64, stream: u32, rate: FrameRate, path: CameraPath, gyro: Option<Gyro>, settings: Settings) -> Result<Stabilization> {
        ensure!(!path.is_empty(), "the camera path is empty");
        ensure!(gyro.as_ref().is_none_or(|g| [g.focal.len(), g.turns.len(), g.rows.len()] == [path.len(); 3]), "the recorded path has not as many frames as it says");
        let mut path = path;
        path.motion.iter_mut().for_each(|m| m.m = stored(&m.m));
        let (pull, held) = solved(&path, gyro.as_ref(), &settings, rate)?;
        let gyro = gyro.map(Arc::new);
        Ok(Stabilization { fingerprint, stream, rate, path: Arc::new(path), gyro, settings, pull: Arc::new(pull), held: Arc::new(held), zooms: Zooms::default() })
    }
    /// The same measurement with other settings; the camera is solved again only when it moves differently with them. The model can only be reduced,
    /// not raised above what was measured.
    pub fn with(&self, settings: Settings) -> Result<Stabilization> {
        settings.check()?;
        let (pull, held) = match settings.moves_like(&self.settings) {
            true => (self.pull.clone(), self.held.clone()),
            false => {
                let (p, h) = solved(&self.path, self.gyro.as_deref(), &settings, self.rate)?;
                (Arc::new(p), Arc::new(h))
            }
        };
        Ok(Stabilization { settings, pull, held, path: self.path.clone(), gyro: self.gyro.clone(), zooms: Zooms::default(), ..*self })
    }
    /// Works out what drawing at full strength needs.
    pub fn prepare(&self) {
        self.zoom(0, 1.0, 0.0);
    }
    /// What tells this measurement from every other.
    pub fn measurement(&self) -> u64 {
        let mut b: Vec<u8> = Vec::with_capacity(self.path.len() * 65 + 32);
        b.extend(self.fingerprint.to_le_bytes());
        b.extend(self.path.first.to_le_bytes());
        // numbers in a file may lose their last bit
        b.extend((self.path.aspect as f32).to_le_bytes());
        b.extend((self.path.readout as f32).to_le_bytes());
        for m in &self.path.motion {
            b.push(m.cut as u8);
            m.m.0[..8].iter().for_each(|v| b.extend(v.to_le_bytes()));
        }
        if let Some(g) = &self.gyro {
            g.rows.iter().flatten().flatten().chain(&g.focal).chain(g.turns.iter().flatten()).for_each(|v| b.extend(v.to_le_bytes()));
            g.lens.iter().flatten().for_each(|v| b.extend((*v as f32).to_le_bytes()));
        }
        hash64(&b, 5)
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    /// What the crop of `max_zoom` did not hold, the least of every shot; None where it held everything.
    pub fn held(&self) -> Option<Held> {
        self.held.iter().fold(None::<Held>, |a, h| Some(a.map_or(*h, |a| a.least(h)))).filter(|h| !h.nothing())
    }
    /// True when the clip's frame has been analysed; other frames use the nearest one that has.
    pub fn covers(&self, frame: i64) -> bool {
        frame >= self.path.first && frame < self.path.first + self.path.len() as i64
    }
    fn index(&self, frame: i64) -> usize {
        (frame - self.path.first).clamp(0, self.path.len() as i64 - 1) as usize
    }
    pub fn rolling_shutter(&self) -> bool {
        self.settings.rolling_shutter && self.path.readout > 0.0
    }
    /// Shake before and after at full strength, as `quality::shake` measures it: the median over the frames, pixels of a 1080-line picture.
    pub fn shake(&self) -> (f32, f32) {
        let fps = self.rate.fps();
        let mut after = CameraPath::clone(&self.path);
        for i in 1..after.len() {
            let now = compose(&inverse(&self.centered(i, 1.0, 1.0)), &self.path.motion[i].m);
            after.motion[i].m = compose(&now, &self.centered(i - 1, 1.0, 1.0));
        }
        let median = |p: &CameraPath| {
            let mut v = crate::quality::shake(p, fps);
            let m = v.len() / 2;
            if v.is_empty() { 0.0 } else { *v.select_nth_unstable_by(m, f32::total_cmp).1 }
        };
        (median(&self.path), median(&after))
    }
    /// Full strength, automatic zoom.
    pub fn transform_at(&self, frame: i64) -> Mat3 {
        self.transform(frame, 1.0, 0.0)
    }
    pub fn transform(&self, frame: i64, strength: f64, zoom: f64) -> Mat3 {
        let i = self.index(frame);
        let zoom = self.zoom(i, strength, zoom);
        match self.glass() {
            Some(g) if g.lens.is_some() => self.through(g, i, strength, zoom),
            _ => self.to_unit(&self.centered(i, strength, zoom)),
        }
    }
    /// What has to be drawn through a lens, or by columns.
    fn glass(&self) -> Option<&Gyro> {
        self.gyro.as_deref().filter(|g| g.lens.is_some() || g.across && self.rolling_shutter())
    }
    /// How a recorded path is drawn that homographies cannot draw: point of the stabilised picture -> `before` -> direction (through the lens, if there is
    /// one) -> the turn of its row -> picture: `0.5 + scale * point`.
    pub fn lens(&self, frame: i64, strength: f64, zoom: f64) -> Option<Lens> {
        let g = self.glass()?;
        let i = self.index(frame);
        let (f, a) = (g.focal[i] as f64, self.path.aspect);
        let k = 1.0 / self.zoom(i, strength, zoom) / f;
        let before = scaling(k * a, k).mul(&translation([-0.5, -0.5]));
        Some(Lens { before, scale: [f / a, f], bend: g.lens, across: g.across })
    }
    /// The turn of a frame's row, `r` from -0.5 to 0.5, that takes a direction of the steady camera to one of the camera as it was.
    fn turned(&self, g: &Gyro, i: usize, strength: f64, r: f64) -> Mat3 {
        let steady = gyro::turn(gyro::axis_of(&gyro::unseen(&self.pull[i], g.focal[i] as f64)).map(|v| v * strength));
        gyro::matrix(gyro::times(gyro::turn(self.late_turn(g, i, strength, r)), steady))
    }
    /// How much further than at its middle row the camera had turned at a row, `r` from -0.5 to 0.5.
    fn late_turn(&self, g: &Gyro, i: usize, strength: f64, r: f64) -> gyro::V3 {
        if !self.rolling_shutter() {
            return [0.0; 3];
        }
        let x = (r + 0.5).clamp(0.0, 1.0) * (gyro::ROWS - 1) as f64;
        let k = (x as usize).min(gyro::ROWS - 2);
        let t = x - k as f64;
        std::array::from_fn(|c| (g.rows[i][k][c] as f64 * (1.0 - t) + g.rows[i][k + 1][c] as f64 * t) * strength)
    }
    /// Where a centred point of the steady picture lies in the source, centred, through the lens.
    fn place(&self, g: &Gyro, i: usize, turn: &Mat3, zoom: f64, p: P2) -> Option<P2> {
        let f = g.focal[i] as f64;
        let d = turn.apply(gyro::ray(g.lens.as_ref(), [p[0] / zoom / f, p[1] / zoom / f]));
        gyro::point(g.lens.as_ref(), d).map(|q| [q[0] * f, q[1] * f])
    }
    /// The homography that comes nearest to what a lens does: exact in four places of the picture.
    fn through(&self, g: &Gyro, i: usize, strength: f64, zoom: f64) -> Mat3 {
        let turn = self.turned(g, i, strength.clamp(0.0, 1.0), 0.0);
        let from = CORNERS.map(|c| [c[0] * self.path.aspect * 0.3, c[1] * 0.3]);
        let to = from.map(|p| self.place(g, i, &turn, zoom, p));
        match to {
            [Some(a), Some(b), Some(c), Some(d)] => four(&from, &[a, b, c, d]).map_or(Mat3::ID, |m| self.to_unit(&m)),
            _ => self.to_unit(&self.centered(i, strength, zoom)),
        }
    }
    /// One matrix per source row k / (n - 1), for rolling shutter.
    pub fn rows(&self, frame: i64, strength: f64, zoom: f64, n: usize) -> Vec<Mat3> {
        let i = self.index(frame);
        if let Some(g) = self.glass() {
            return (0..n.max(2)).map(|k| self.turned(g, i, strength.clamp(0.0, 1.0), k as f64 / (n.max(2) - 1) as f64 - 0.5)).collect();
        }
        let m = self.centered(i, strength, self.zoom(i, strength, zoom));
        if let Some(g) = &self.gyro {
            let (f, s) = (g.focal[i] as f64, strength.clamp(0.0, 1.0));
            let late = |k: usize| gyro::seen(&gyro::matrix(gyro::turn(self.late_turn(g, i, s, k as f64 / (n.max(2) - 1) as f64 - 0.5))), f, f);
            return (0..n.max(2)).map(|k| self.to_unit(&compose(&late(k), &m))).collect();
        }
        let readout = if self.rolling_shutter() { self.path.readout * strength.clamp(0.0, 1.0) } else { 0.0 };
        (0..n.max(2)).map(|k| self.to_unit(&compose(&self.late(i, readout * (k as f64 / (n.max(2) - 1) as f64 - 0.5)), &m))).collect()
    }
    /// Smallest zoom that never shows a border, per shot (static) or at this frame (adaptive).
    pub fn auto_zoom(&self, frame: i64, strength: f64) -> f64 {
        self.zoom(self.index(frame), strength, 0.0)
    }
    /// Zoom at which a frame shows no border, at this strength.
    pub fn needed_at(&self, frame: i64, strength: f64) -> f64 {
        self.needed(self.index(frame), strength)
    }
    /// How much larger than it was shot the picture is at a frame, automatic zoom and full strength.
    pub fn enlargement(&self, frame: i64) -> f64 {
        let i = self.index(frame);
        let m = self.centered(i, 1.0, self.zoom(i, 1.0, 0.0)).0;
        1.0 / (m[0] * m[4] - m[1] * m[3]).abs().sqrt().max(1e-6)
    }
    fn zoom(&self, i: usize, strength: f64, zoom: f64) -> f64 {
        if zoom > 0.0 {
            return zoom;
        }
        let x = strength.clamp(0.0, 1.0) * STEPS as f64;
        let k = (x.floor() as usize).min(STEPS - 1);
        let (lo, hi) = (self.zoom_table(k)[i], self.zoom_table(k + 1)[i]);
        lo + (hi - lo) * (x - k as f64)
    }
    fn zoom_table(&self, step: usize) -> Arc<Vec<f64>> {
        let mut g = self.zooms.0.lock().unwrap_or_else(|e| e.into_inner());
        g.entry(step)
            .or_insert_with(|| {
                let strength = step as f64 / STEPS as f64;
                let need: Vec<f64> = (0..self.path.len()).into_par_iter().map(|k| self.needed(k, strength)).collect();
                let mut out = vec![1.0; need.len()];
                for (a, b) in self.path.shots() {
                    match self.settings.zoom {
                        ZoomMode::Static => out[a..b].fill(need[a..b].iter().cloned().fold(1.0, f64::max)),
                        ZoomMode::Adaptive => {
                            let r = (self.rate.fps() * 0.8).round().max(2.0) as usize;
                            let low = lower_envelope(&need[a..b].iter().map(|v| -v).collect::<Vec<_>>(), r);
                            out[a..b].iter_mut().zip(low).for_each(|(o, v)| *o = -v);
                        }
                    }
                }
                Arc::new(out)
            })
            .clone()
    }
    /// Motion of the picture `t` frames after the middle row, as a matrix.
    fn late(&self, i: usize, t: f64) -> Mat3 {
        if t == 0.0 {
            return Mat3::ID;
        }
        // the drift is linear in position for affine motion, so three points define it
        let p = |x: P2| {
            let d = self.path.drift(i, x, t);
            [x[0] + d[0], x[1] + d[1]]
        };
        let (o, x, y) = (p([0.0, 0.0]), p([1.0, 0.0]), p([0.0, 1.0]));
        Mat3([x[0] - o[0], y[0] - o[0], o[0], x[1] - o[1], y[1] - o[1], o[1], 0.0, 0.0, 1.0])
    }
    fn centered(&self, i: usize, strength: f64, zoom: f64) -> Mat3 {
        compose(&blend(&self.pull[i], strength.clamp(0.0, 1.0)), &scaling(1.0 / zoom, 1.0 / zoom))
    }
    fn to_unit(&self, m: &Mat3) -> Mat3 {
        let n = scaling(1.0 / self.path.aspect, 1.0).mul(&translation([self.path.aspect * 0.5, 0.5]));
        normalized(&n.mul(m).mul(&n.inverse()))
    }
    /// Zoom at which frame `i` covers the whole output.
    fn needed(&self, i: usize, strength: f64) -> f64 {
        if let Some(g) = self.glass() {
            return self.needed_through(g, i, strength.clamp(0.0, 1.0));
        }
        self.needed_of(i, &self.pull[i], strength)
    }
    /// The same, were the crop of frame `i` moved by `pull`.
    fn needed_of(&self, i: usize, pull: &Mat3, strength: f64) -> f64 {
        let b = blend(pull, strength.clamp(0.0, 1.0));
        let readout = if self.rolling_shutter() { self.path.readout * strength.clamp(0.0, 1.0) } else { 0.0 };
        let ends = match (readout > 0.0, &self.gyro) {
            (true, Some(g)) => {
                let (f, s) = (g.focal[i] as f64, strength.clamp(0.0, 1.0));
                [-0.5, 0.0, 0.5].map(|r| normalized(&compose(&gyro::seen(&gyro::matrix(gyro::turn(self.late_turn(g, i, s, r))), f, f), &b)))
            }
            (true, None) => [-0.5, 0.0, 0.5].map(|r| normalized(&compose(&self.late(i, readout * r), &b))),
            (false, _) => [b; 3],
        };
        let half = [self.path.aspect * 0.5, 0.5];
        // a corner of the output lies at m * (corner / zoom): how small the crop has to be follows from each border by itself
        let size = |margin: f64| {
            let mut size = 1.0f64;
            for m in ends.iter().map(|m| &m.0) {
                for c in CORNERS {
                    let c = [c[0] * half[0], c[1] * half[1]];
                    let w = m[6] * c[0] + m[7] * c[1];
                    for axis in 0..2 {
                        let (a, t) = (m[axis * 3] * c[0] + m[axis * 3 + 1] * c[1], m[axis * 3 + 2]);
                        let limit = half[axis] - margin;
                        for side in [-1.0, 1.0] {
                            let (grows, room) = (side * a - limit * w, limit * m[8] - side * t);
                            if room <= 0.0 {
                                size = 0.0
                            } else if grows > 0.0 {
                                size = size.min(room / grows)
                            }
                        }
                    }
                }
            }
            size
        };
        // a picture that is not moved is not touched; one that is keeps the soft edge of its last pixels outside
        if size(0.0) >= 1.0 {
            return 1.0;
        }
        (1.0 / size(EDGE).max(1.0 / MOST)).min(MOST)
    }
}
impl Stabilization {
    /// The same through a lens: how small the crop has to be so that its border lies in the source.
    fn needed_through(&self, g: &Gyro, i: usize, strength: f64) -> f64 {
        let half = [self.path.aspect * 0.5, 0.5];
        let turns = [-0.5, 0.0, 0.5].map(|r| self.turned(g, i, strength, r));
        let border: Vec<P2> = (0..24)
            .map(|k| {
                let (side, t) = (k / 6, (k % 6) as f64 / 3.0 - 1.0);
                match side {
                    0 => [half[0] * t, -half[1]],
                    1 => [half[0], half[1] * t],
                    2 => [-half[0] * t, half[1]],
                    _ => [-half[0], -half[1] * t],
                }
            })
            .collect();
        let inside = |zoom: f64, margin: f64| {
            turns.iter().all(|t| border.iter().all(|p| self.place(g, i, t, zoom, *p).is_some_and(|q| q[0].abs() <= half[0] - margin && q[1].abs() <= half[1] - margin)))
        };
        if inside(1.0, -1e-6) {
            return 1.0;
        }
        let (mut lo, mut hi) = (1.0, 2.0);
        while hi < MOST && !inside(hi, EDGE) {
            (lo, hi) = (hi, hi * 2.0)
        }
        for _ in 0..16 {
            let m = (lo + hi) * 0.5;
            if inside(m, EDGE) { hi = m } else { lo = m }
        }
        hi.min(MOST)
    }
}
/// How a picture that was recorded through a lens is drawn (`Stabilization::lens`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Lens {
    pub before: Mat3,
    pub scale: P2,
    /// None: a pinhole.
    pub bend: Option<[f64; 4]>,
    /// The turn is that of a column.
    pub across: bool,
}
/// The homography that takes four points to four others.
pub fn four(a: &[P2; 4], b: &[P2; 4]) -> Option<Mat3> {
    let mut m = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let ([x, y], [u, v]) = (a[i], b[i]);
        m[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        m[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for i in 0..8 {
        let p = (i..8).max_by(|p, q| m[*p][i].abs().total_cmp(&m[*q][i].abs()))?;
        m.swap(i, p);
        if m[i][i].abs() < 1e-12 {
            return None;
        }
        for r in 0..8 {
            if r != i {
                let k = m[r][i] / m[i][i];
                for c in i..9 {
                    m[r][c] -= k * m[i][c]
                }
            }
        }
    }
    Some(Mat3(std::array::from_fn(|i| if i == 8 { 1.0 } else { m[i][8] / m[i][i] })))
}
/// Border of the source that is never shown, picture heights: half a pixel of 1080 lines.
const EDGE: f64 = 0.0005;
/// Frames that cannot cover the output (a measurement gone wrong) are not enlarged further.
const MOST: f64 = 16.0;
/// The virtual camera of every shot.
fn solved(path: &CameraPath, gyro: Option<&Gyro>, settings: &Settings, rate: FrameRate) -> Result<(Vec<Mat3>, Vec<Held>)> {
    settings.check()?;
    ensure!(
        (settings.model == Model::Gyro) == gyro.is_some(),
        "the camera was {} for this clip; analyse it again with mode={}",
        if gyro.is_some() { "taken as it was recorded" } else { "measured in the picture" },
        if gyro.is_some() { "similarity" } else { "gyro" }
    );
    ensure!(
        settings.model != Model::Perspective || path.model == Model::Perspective,
        "the clip was analysed without perspective; analyse it again with model=perspective"
    );
    if let Some(g) = gyro {
        return solved_turns(path, g, settings, rate);
    }
    let parts: Vec<(Vec<Mat3>, Held)> =
        path.shots().into_par_iter().map(|(a, b)| solve::solve_shot(path, gyro, a, b, settings, rate.fps())).collect::<Result<_>>()?;
    let mut all: Vec<Mat3> = parts.iter().flat_map(|p| &p.0).map(stored).collect();
    let mut held: Vec<Held> = parts.iter().map(|p| p.1).collect();
    within_zoom(path, settings, rate, &mut all, &mut held);
    Ok((all, held))
}
/// Where the crop would have to be smaller than `max_zoom` allows (shake that is more than it holds, the rows that are straightened beside it), the picture is
/// moved less there, and smoothly so: the crop is never larger than was asked for, but where the rows alone need more. What is moved less is where the
/// crop is (it follows the camera more); scale, roll and perspective only by one share for the whole shot where they alone do not fit (`Held`).
fn within_zoom(path: &CameraPath, settings: &Settings, rate: FrameRate, all: &mut [Mat3], held: &mut [Held]) {
    let fps = rate.fps();
    let it = Stabilization { fingerprint: 0, stream: 0, rate, path: Arc::new(path.clone()), gyro: None, settings: *settings, pull: Arc::new(vec![]), held: Arc::default(), zooms: Zooms::default() };
    // a pull is where it takes the middle of the picture, after the rest of it
    let parts = |m: &Mat3| -> (P2, Mat3) {
        let t = apply(m, [0.0, 0.0]);
        (t, compose(&translation([-t[0], -t[1]]), m))
    };
    let largest = |fits: &dyn Fn(f64) -> bool| -> f64 {
        if fits(1.0) {
            return 1.0;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..12 {
            let m = (lo + hi) * 0.5;
            if fits(m) { lo = m } else { hi = m }
        }
        lo
    };
    for (n, (a, b)) in path.shots().into_iter().enumerate() {
        let most = |i: usize| settings.max_zoom.max(it.needed_of(i, &Mat3::ID, 1.0) * 1.001);
        let over: Vec<usize> = (a..b).into_par_iter().filter(|i| it.needed_of(*i, &all[*i], 1.0) > settings.max_zoom * 1.005 && it.needed_of(*i, &all[*i], 1.0) > most(*i)).collect();
        if over.is_empty() {
            continue;
        }
        let turns = over.par_iter().map(|i| largest(&|k| it.needed_of(*i, &blend(&parts(&all[*i]).1, k), 1.0) <= most(*i))).reduce(|| 1.0, f64::min);
        let free: Vec<f64> = (a..b)
            .into_par_iter()
            .map(|i| {
                let (t, rest) = parts(&all[i]);
                let rest = blend(&rest, turns);
                largest(&|k| it.needed_of(i, &compose(&translation([t[0] * k, t[1] * k]), &rest), 1.0) <= most(i))
            })
            .collect();
        let k = lower_envelope(&free, (fps * 0.5).ceil().max(2.0) as usize);
        for (i, k) in (a..b).zip(&k) {
            let (t, rest) = parts(&all[i]);
            all[i] = stored(&compose(&translation([t[0] * k, t[1] * k]), &blend(&rest, turns)));
        }
        held[n] = Held { shifts: held[n].shifts.min(k.iter().cloned().fold(1.0, f64::min)), turns: held[n].turns * turns };
    }
}
/// The virtual camera of recorded turns. The solver knows shifts and rolls alone: what perspective, the lens and the rows take beside them is seen
/// afterwards, the crop it plans with is made tighter until that fits, and what still does not turns less.
fn solved_turns(path: &CameraPath, g: &Gyro, settings: &Settings, rate: FrameRate) -> Result<(Vec<Mat3>, Vec<Held>)> {
    let fps = rate.fps();
    let base = Stabilization { fingerprint: 0, stream: 0, rate, path: Arc::new(path.clone()), gyro: Some(Arc::new(g.clone())), settings: *settings, pull: Arc::new(vec![]), held: Arc::default(), zooms: Zooms::default() };
    let mut all: Vec<Mat3> = vec![Mat3::ID; path.len()];
    let mut held = vec![Held::default(); path.shots().len()];
    for (n, (a, b)) in path.shots().into_iter().enumerate() {
        let mut tight = *settings;
        let mut need = vec![];
        for _ in 0..4 {
            let (part, h) = solve::solve_shot(path, Some(g), a, b, &tight, fps)?;
            all[a..b].iter_mut().zip(&part).for_each(|(o, m)| *o = stored(m));
            held[n] = h;
            let now = Stabilization { pull: Arc::new(all.clone()), ..base.clone() };
            need = (a..b).into_par_iter().map(|i| now.needed(i, 1.0)).collect();
            let worst = need.iter().cloned().fold(1.0, f64::max);
            if worst <= settings.max_zoom * 1.01 || tight.max_zoom <= 1.011 {
                break;
            }
            let k = ((settings.max_zoom - 1.0) / (worst - 1.0)).clamp(0.4, 0.97);
            tight.max_zoom = (1.0 + (tight.max_zoom - 1.0) * k).max(1.01);
        }
        if need.iter().all(|z| *z <= settings.max_zoom * 1.01) {
            continue;
        }
        // where the view turns, smoothly less there; the roll only by one share for the whole shot, where it alone does not fit (one that changed
        // from frame to frame would roll the picture by itself, slower than shake)
        let fits = |i: usize, w: [f64; 3]| -> f64 {
            let f = g.focal[i] as f64;
            let mut p = vec![Mat3::ID; i + 1];
            p[i] = gyro::seen(&gyro::matrix(gyro::turn(w)), f, f);
            Stabilization { pull: Arc::new(p), ..base.clone() }.needed(i, 1.0)
        };
        let largest = |ok: &dyn Fn(f64) -> bool| -> f64 {
            if ok(1.0) {
                return 1.0;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..8 {
                let m = (lo + hi) * 0.5;
                if ok(m) { lo = m } else { hi = m }
            }
            lo
        };
        let axes: Vec<[f64; 3]> = (a..b).map(|i| gyro::axis_of(&gyro::unseen(&all[i], g.focal[i] as f64))).collect();
        // (the rows alone may take more than that)
        let most: Vec<f64> = (a..b).into_par_iter().map(|i| settings.max_zoom.max(fits(i, [0.0; 3]) * 1.001)).collect();
        let roll = (a..b)
            .into_par_iter()
            .filter(|i| need[i - a] > settings.max_zoom)
            .map(|i| largest(&|k| fits(i, [0.0, 0.0, axes[i - a][2] * k]) <= most[i - a]))
            .reduce(|| 1.0, f64::min);
        let free: Vec<f64> = (a..b)
            .into_par_iter()
            .map(|i| {
                let v = axes[i - a];
                largest(&|k| fits(i, [v[0] * k, v[1] * k, v[2] * roll]) <= most[i - a])
            })
            .collect();
        let part = lower_envelope(&free, (fps * 0.5).ceil().max(2.0) as usize);
        for (i, k) in (a..b).zip(&part) {
            let (v, f) = (axes[i - a], g.focal[i] as f64);
            all[i] = gyro::seen(&gyro::matrix(gyro::turn([v[0] * k, v[1] * k, v[2] * roll])), f, f);
        }
        held[n] = Held { shifts: held[n].shifts.min(part.iter().cloned().fold(1.0, f64::min)), turns: held[n].turns * roll };
    }
    Ok((all.iter().map(stored).collect(), held))
}
/// With the digits a file holds, so that what was solved and what was read again are the same.
fn stored(m: &Mat3) -> Mat3 {
    Mat3(normalized(m).0.map(|v| v as f32 as f64))
}
const CORNERS: [P2; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
/// Identity -> m. Straight in the elements: the set of crops that stay inside the picture is convex, so a partial correction never shows a border
/// that the full one does not.
fn blend(m: &Mat3, k: f64) -> Mat3 {
    let m = normalized(m);
    Mat3(std::array::from_fn(|i| Mat3::ID.0[i] + (m.0[i] - Mat3::ID.0[i]) * k))
}

// ------------------------------------------------------------------ file
const MAGIC: &[u8; 8] = b"PNSTAB1\n";
/// Counts up when the solver finds other cameras: what an older one found is solved again, the measurement stays.
const SOLVER: u32 = 4;
#[derive(Serialize, Deserialize)]
struct Header {
    /// Hexadecimal: JSON numbers do not hold 64 bits.
    fingerprint: String,
    stream: u32,
    rate: FrameRate,
    first: i64,
    aspect: f64,
    model: Model,
    readout: f64,
    settings: Settings,
    frames: usize,
    #[serde(default)]
    solver: u32,
    /// Behind the frames lie what each of them has of a recorded path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gyro: Option<Told>,
    /// Per shot, where the crop did not hold what was asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    held: Vec<Held>,
}
#[derive(Serialize, Deserialize)]
struct Told {
    from: String,
    sync: f64,
    agrees: Option<f32>,
    focal: gyro::FocalFrom,
    #[serde(default)]
    as_said: bool,
    lens: Option<[f64; 4]>,
    across: bool,
}
/// Numbers of a frame of a recorded path.
const TURNS: usize = 1 + 4 + gyro::ROWS * 3;
impl Stabilization {
    /// 8 + 4 + JSON header + 66 bytes per frame (+ 224 per frame of a recorded path) + 8.
    pub fn to_bytes(&self) -> Vec<u8> {
        let h = Header {
            fingerprint: format!("{:016x}", self.fingerprint),
            stream: self.stream,
            rate: self.rate,
            first: self.path.first,
            aspect: self.path.aspect,
            model: self.path.model,
            readout: self.path.readout,
            settings: self.settings,
            frames: self.path.len(),
            solver: SOLVER,
            gyro: self.gyro.as_ref().map(|g| Told { from: g.from.clone(), sync: g.sync, agrees: g.agrees, focal: g.focal_from, as_said: g.as_said, lens: g.lens, across: g.across }),
            held: if self.held.iter().all(Held::nothing) { vec![] } else { self.held.to_vec() },
        };
        let json = serde_json::to_vec(&h).unwrap_or_default();
        let mut o = MAGIC.to_vec();
        o.extend_from_slice(&(json.len() as u32).to_le_bytes());
        o.extend_from_slice(&json);
        for (m, p) in self.path.motion.iter().zip(self.pull.iter()) {
            o.push(m.cut as u8);
            o.push((m.confidence.clamp(0.0, 1.0) * 255.0).round() as u8);
            for v in m.m.0[..8].iter().chain(&p.0[..8]) {
                o.extend_from_slice(&(*v as f32).to_le_bytes());
            }
        }
        if let Some(g) = &self.gyro {
            for ((f, t), r) in g.focal.iter().zip(&g.turns).zip(&g.rows) {
                std::iter::once(f).chain(t).chain(r.iter().flatten()).for_each(|v| o.extend_from_slice(&v.to_le_bytes()))
            }
        }
        o.extend_from_slice(&hash64(&o, 1).to_le_bytes());
        o
    }
    pub fn from_bytes(d: &[u8]) -> Result<Stabilization> {
        ensure!(d.len() > 20 && d.starts_with(b"PNSTAB"), "not a stabilization file");
        ensure!(d.starts_with(MAGIC), "this stabilization file was written by a newer version of Pounce");
        let (body, sum) = d.split_at(d.len() - 8);
        ensure!(hash64(body, 1).to_le_bytes() == sum, "the stabilization file is damaged; analyse the clip again");
        let n = u32::from_le_bytes(body[8..12].try_into()?) as usize;
        ensure!(body.len() >= 12 + n, "the stabilization file is damaged; analyse the clip again");
        let h: Header = serde_json::from_slice(&body[12..12 + n]).context("stabilization header")?;
        let rows = &body[12 + n..];
        let each = 66 + if h.gyro.is_some() { TURNS * 4 } else { 0 };
        ensure!(h.frames > 0 && rows.len() == h.frames.saturating_mul(each), "the stabilization file is damaged; analyse the clip again");
        let (rows, turns) = rows.split_at(h.frames * 66);
        ensure!(
            h.aspect.is_finite() && h.aspect > 0.0 && (0.0..=1.0).contains(&h.readout) && h.rate.num > 0 && h.rate.den > 0,
            "the stabilization file has impossible values"
        );
        h.settings.check()?;
        let (mut motion, mut pull) = (Vec::with_capacity(h.frames), Vec::with_capacity(h.frames));
        for r in rows.as_chunks::<66>().0 {
            let mat = |o: usize| -> Mat3 {
                let mut m = Mat3::ID;
                for (k, v) in m.0[..8].iter_mut().enumerate() {
                    *v = f32::from_le_bytes([r[o + k * 4], r[o + k * 4 + 1], r[o + k * 4 + 2], r[o + k * 4 + 3]]) as f64;
                }
                m
            };
            let (m, p) = (mat(2), mat(34));
            ensure!(is_finite(&m) && is_finite(&p), "the stabilization file has impossible values");
            motion.push(Motion { m, confidence: r[1] as f32 / 255.0, cut: r[0] != 0, sigma: 0.0, depth: None });
            pull.push(p);
        }
        let path = CameraPath { first: h.first, aspect: h.aspect, model: h.model, readout: h.readout, motion };
        let gyro = h.gyro.map(|t| {
            let v: Vec<f32> = turns.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            let mut g = Gyro { from: t.from, sync: t.sync, agrees: t.agrees, focal_from: t.focal, as_said: t.as_said, lens: t.lens, across: t.across, focal: vec![], turns: vec![], rows: vec![] };
            for r in v.as_chunks::<TURNS>().0 {
                g.focal.push(r[0]);
                g.turns.push([r[1], r[2], r[3], r[4]]);
                g.rows.push(std::array::from_fn(|k| std::array::from_fn(|c| r[5 + k * 3 + c])))
            }
            (v.iter().all(|v| v.is_finite()) && g.focal.iter().all(|f| *f > 1e-3)).then_some(g).context("the stabilization file has impossible values")
        });
        let gyro = gyro.transpose()?;
        let shots = path.shots().len();
        let mut held = if h.held.len() == shots { h.held } else { vec![Held::default(); shots] };
        if h.solver != SOLVER {
            (pull, held) = solved(&path, gyro.as_ref(), &h.settings, h.rate)?
        }
        Ok(Stabilization {
            fingerprint: u64::from_str_radix(&h.fingerprint, 16).context("stabilization fingerprint")?,
            stream: h.stream,
            rate: h.rate,
            path: Arc::new(path),
            gyro: gyro.map(Arc::new),
            settings: h.settings,
            pull: Arc::new(pull),
            held: Arc::new(held),
            zooms: Zooms::default(),
        })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &self.to_bytes())
    }
    /// `media`: fingerprint the file must belong to.
    pub fn load(path: &Path, media: u64) -> Result<Stabilization> {
        let d = pn_base::bounded::read(path, pn_base::bounded::PICTURE).with_context(|| format!("cannot read {}", path.display()))?;
        let s = Stabilization::from_bytes(&d).with_context(|| path.display().to_string())?;
        ensure!(s.fingerprint == media, "{} belongs to other media; analyse the clip again", path.display());
        Ok(s)
    }
}
/// Where the measurement that a clip's settings ask for is kept. The name says everything it is made from, so every clip with the same media and
/// range shares it, and it is the same one when it was made again on another Mac.
pub fn file(fingerprint: u64, stream: u32, s: &pn_model::Stabilize) -> PathBuf {
    cache::cached("stabilize", &name(fingerprint, stream, s))
}
fn name(fingerprint: u64, stream: u32, s: &pn_model::Stabilize) -> String {
    // what a person says of a recorded path counts for it alone: the names of the others are as they were
    let key = match s.measured {
        pn_model::StabModel::Gyro => serde_json::to_vec(&(s.first, s.last, s.measured, s.readout, s.focal, s.sync)),
        _ => serde_json::to_vec(&(s.first, s.last, s.measured, s.readout)),
    };
    let key = key.unwrap_or_default();
    format!("{fingerprint:016x}-{stream}-{:016x}.pnstab", hash64(&key, 3))
}
/// Another file has taken the place of a recording (`mask::follow`): the measurement for `old` is there for `new`, the same in its frames.
pub fn follow((from, old): (u64, &pn_model::Stabilize), (to, new): (u64, &pn_model::Stabilize), stream: u32, by: i64) -> Result<()> {
    let p = cache_dir().join("stabilize").join(name(to, stream, new));
    if p.is_file() {
        return Ok(());
    }
    let Ok(mut x) = Stabilization::load(&file(from, stream, old), from) else { return Ok(()) };
    x.fingerprint = to;
    Arc::make_mut(&mut x.path).first += by;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).with_context(|| format!("cannot make {}", d.display()))?;
    }
    x.save(&p)
}
/// Measures what the settings of a clip ask for, keeps the measurement and solves the virtual camera.
/// `file`: where the recording is, whose own words a recorded path is taken from.
pub fn make(src: &Arc<dyn VideoSource>, file: &Path, fingerprint: u64, stream: u32, s: &pn_model::Stabilize, ctl: &Ctl) -> Result<Arc<Stabilization>> {
    let readout = match s.readout {
        pn_model::StabReadout::Off => Readout::Off,
        pn_model::StabReadout::Measure => Readout::Measure,
        pn_model::StabReadout::Ms(ms) => Readout::Known(ms * 1e-3 * src.info().rate.fps()),
    };
    let last = src.frame_count() - 1;
    ensure!(s.first <= s.last && s.first <= last, "frames {} to {} are not in the media", s.first, s.last);
    let set = Settings::from(s);
    set.check()?;
    let (path, recorded) = match s.measured {
        pn_model::StabModel::Gyro => {
            let rec = gyro::read(file, stream, s.first.max(0), s.last.min(last))?;
            let i = src.info();
            // a picture 36 mm wide
            let focal = s.focal.map(|mm| mm / 36.0 * i.width.max(1) as f64 / i.height.max(1) as f64);
            let (p, g) = gyro::measure(src, &rec, &gyro::Given { focal, sync: s.sync.map(|ms| ms * 1e-3), readout }, ctl)?;
            (p, Some(g))
        }
        pn_model::StabModel::Perforations => (crate::perforations::measure(src, s.first.max(0), s.last.min(last), ctl)?, None),
        _ => {
            let o = CameraOptions { model: s.measured.into(), readout, ..Default::default() };
            (crate::camera::analyze(src, s.first.max(0), s.last.min(last), &o, ctl)?, None)
        }
    };
    let x = Stabilization::recorded(fingerprint, stream, src.info().rate, path, recorded, set)?;
    // kept under the name of what was measured, if it still is that
    src.unchanged()?;
    let p = cache_dir().join("stabilize").join(name(fingerprint, stream, s));
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).with_context(|| format!("cannot make {}", d.display()))?;
    }
    x.save(&p)?;
    // what is in the file, not what led to it
    let x = Arc::new(Stabilization::load(&p, fingerprint)?);
    x.prepare();
    store::put(&p, &x);
    Ok(x)
}
/// Analyses frames `from..=to` and solves the virtual camera.
pub fn analyze(
    src: &Arc<dyn VideoSource>,
    fingerprint: u64,
    stream: u32,
    from: i64,
    to: i64,
    camera: &CameraOptions,
    settings: Settings,
    ctl: &Ctl,
) -> Result<Stabilization> {
    settings.check()?;
    let o = CameraOptions { model: settings.model, ..*camera };
    let path = crate::camera::analyze(src, from, to, &o, ctl)?;
    Stabilization::new(fingerprint, stream, src.info().rate, path, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::shake;
    const N: usize = 240;
    const ASPECT: f64 = 16.0 / 9.0;
    /// A path without measurement error: these tests are about the solver.
    fn path(f: &impl Fn(f64) -> Mat3, model: Model) -> CameraPath {
        let motion = (0..N)
            .map(|i| {
                if i == 0 {
                    Motion { m: Mat3::ID, confidence: 1.0, cut: false, sigma: 0.0, depth: None }
                } else {
                    Motion { m: compose(&f(i as f64), &inverse(&f(i as f64 - 1.0))), confidence: 1.0, cut: false, sigma: 0.0, depth: None }
                }
            })
            .collect();
        CameraPath { first: 0, aspect: ASPECT, model, readout: 0.0, motion }
    }
    /// The crop is never larger than max_zoom asks, also where the rows that are straightened beside the smoothing need more than the solver planned with
    /// (feedback of 0.18.0: "1.15 asked, 1.20 to 1.414 given"): the picture is moved less there.
    #[test]
    fn straightened_rows_do_not_enlarge_past_max_zoom() {
        let mut bad = vec![];
        // (shake, readout as a part of the frame): before, the crop grew to 1.19, 1.21, 1.24 and 1.28 here
        for (amount, readout) in [(3.0, 0.3), (5.0, 0.3), (5.0, 0.6), (8.0, 0.5)] {
            let g = hand(0.0, amount);
            let mut p = path(&g, Model::Similarity);
            p.readout = readout;
            let set = Settings { max_zoom: 1.15, ..Default::default() };
            let s = Stabilization::new(7, 0, FrameRate::new(30, 1), p.clone(), set).unwrap();
            let most = (0..N as i64).map(|i| s.enlargement(i)).fold(0.0, f64::max);
            let rows = Stabilization { pull: Arc::new(vec![Mat3::ID; N]), ..s.clone() };
            let alone = (0..N).map(|i| rows.needed(i, 1.0)).fold(0.0, f64::max);
            // (the camera's own going nearer and farther, which is kept, is two per cent at most; where the rows alone need more, they have it)
            if most > 1.15f64.max(alone) * 1.025 {
                bad.push(format!("shake {amount}, readout {readout}: enlarged {most:.3}, the rows alone {alone:.3}"));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    /// Feedback of 0.18.0, a walk at 59.94 frames a second, smooth 1.5 s, max_zoom 1.15: "the picture breathes: zoom and roll pumping, slower than shake".
    /// Where the crop cannot hold what is asked (shake larger than it, rows that are straightened beside it), the correction was cut back frame by frame by
    /// a share that changed over half a second: the picture moved by itself as the share changed. Here the sway needs more than 1.15 holds; the zoom and
    /// roll that the picture shows, in the band slower than shake, are no larger than with room to spare (only where the picture is may follow the camera
    /// more), and what was given up is said.
    #[test]
    fn a_crop_that_runs_out_does_not_breathe() {
        // a walk: sway of the body below a hertz, steps at two, a hand that rolls and nears a little with them
        let fps = 60000.0 / 1001.0;
        let (sx, sy, sr, sz) = (shake(31, 0.006, 0.016), shake(32, 0.006, 0.016), shake(33, 0.006, 0.016), shake(34, 0.006, 0.016));
        let (x, y, r, z) = (shake(35, 0.025, 0.1), shake(36, 0.025, 0.1), shake(37, 0.025, 0.1), shake(38, 0.025, 0.1));
        let walk = move |t: f64| {
            let step = (t / fps * 1.9).fract();
            let jolt = (-step * 9.0).exp() * (step * 26.0).sin();
            Pose {
                pos: [0.05 * sx(t) + 0.015 * x(t), 0.035 * sy(t) + 0.012 * y(t) + 0.02 * jolt],
                scale: 1.0 + 0.004 * sz(t) + 0.002 * z(t),
                rotation: 0.012 * sr(t) + 0.003 * r(t),
                ..Default::default()
            }
            .matrix([0.0; 2])
        };
        let strong = hand(0.0, 5.0);
        let gauss = Method::Gaussian { seconds: 1.5 };
        let mut bad = vec![];
        // (what, frames a second, the camera, how it is smoothed, readout as a part of the frame): the walk asks more of the smoothing than the crop holds;
        // a cinematic path is planned in the crop, and the rows that are straightened beside it ask for more. The zoom and roll are compared with those of
        // the same plan where nothing had to be given up: with room to spare, or (cinematic) without rows, which its plan does not know of
        let cases: [(&str, f64, &dyn Fn(f64) -> Mat3, Method, f64); 5] = [
            ("a walk, smooth 1.5 s", fps, &walk, gauss, 0.0),
            ("a walk, smooth 1.5 s, rows", fps, &walk, gauss, 0.8),
            ("strong shake, smooth 1.5 s, rows", 30.0, &strong, gauss, 0.3),
            ("strong shake, cinematic, rows", 30.0, &strong, Method::Cinematic, 0.3),
            ("strong shake, cinematic, late rows", 30.0, &strong, Method::Cinematic, 0.6),
        ];
        for (name, fps, f, method, readout) in cases {
            let n = (8.0 * fps) as usize;
            let motion: Vec<Motion> = (0..n)
                .map(|i| {
                    let m = if i == 0 { Mat3::ID } else { compose(&f(i as f64), &inverse(&f(i as f64 - 1.0))) };
                    Motion { m, confidence: 1.0, cut: false, sigma: 0.0, depth: None }
                })
                .collect();
            // the zoom and roll that the picture shows of the world, per frame
            let shown = |s: &Stabilization| -> (Vec<f64>, Vec<f64>) {
                (0..n)
                    .map(|i| {
                        let m = compose(&inverse(&f(i as f64)), &s.centered(i, 1.0, 1.0)).0;
                        ((m[0] * m[4] - m[1] * m[3]).abs().sqrt().ln(), m[3].atan2(m[0]))
                    })
                    .unzip()
            };
            let smooth = |v: &[f64], sigma: f64| -> Vec<f64> {
                let r = (sigma * 3.0) as i64;
                (0..n as i64)
                    .map(|i| {
                        let w = |k: i64| (-0.5 * (k as f64 / sigma).powi(2)).exp();
                        let at = |k: i64| v[(i + k).clamp(0, n as i64 - 1) as usize];
                        (-r..=r).map(|k| w(k) * at(k)).sum::<f64>() / (-r..=r).map(w).sum::<f64>()
                    })
                    .collect()
            };
            // slower than shake (a tenth of a second), faster than a deliberate move (about a second)
            let slow = |v: &[f64]| {
                let (a, b) = (smooth(v, 0.1 * fps), smooth(v, 0.8 * fps));
                let e = (1.6 * fps) as usize;
                ((e..n - e).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>() / (n - 2 * e) as f64).sqrt()
            };
            let rate = if fps > 31.0 { FrameRate::new(60000, 1001) } else { FrameRate::new(30, 1) };
            let of = |max_zoom: f64, readout: f64| {
                let p = CameraPath { first: 0, aspect: ASPECT, model: Model::Similarity, readout, motion: motion.clone() };
                Stabilization::new(7, 0, rate, p, Settings { method, max_zoom, ..Default::default() }).unwrap()
            };
            let tight = of(1.15, readout);
            let free = if method == Method::Cinematic { of(1.15, 0.0) } else { of(3.0, readout) };
            // per frame, how far the zoom and roll that the plan corrects are from what is corrected, besides one share for the whole shot
            let share = tight.held().map_or(1.0, |h| h.turns);
            let off = (0..n).fold([0.0f64; 2], |o, i| {
                let rest = |m: &Mat3| {
                    let t = apply(m, [0.0, 0.0]);
                    compose(&translation([-t[0], -t[1]]), m).0
                };
                let (want, got) = (blend(&Mat3(rest(&free.pull[i])), share).0, rest(&tight.pull[i]));
                let zoom = |m: &[f64; 9]| (m[0] * m[4] - m[1] * m[3]).abs().sqrt().ln();
                [o[0].max((zoom(&got) - zoom(&want)).abs() * 100.0), o[1].max((got[3].atan2(got[0]) - want[3].atan2(want[0])).abs().to_degrees())]
            });
            let ((tz, tr), (fz, fr)) = (shown(&tight), shown(&free));
            let (zoom, roll) = ((slow(&tz) * 100.0, slow(&fz) * 100.0), (slow(&tr).to_degrees(), slow(&fr).to_degrees()));
            let most = (0..n as i64).map(|i| tight.enlargement(i)).fold(0.0, f64::max);
            let say = format!(
                "{name}: slow zoom {:.3} % (nothing given up {:.3} %), slow roll {:.4} deg (nothing given up {:.4} deg), enlarged {most:.3}, held {:?}; zoom and roll off the plan by {:.4} %, {:.4} deg at most",
                zoom.0, zoom.1, roll.0, roll.1, tight.held(), off[0], off[1]
            );
            println!("{say}");
            // the crop runs out (that it holds to what was asked is `straightened_rows_do_not_enlarge_past_max_zoom`)
            if free.held().is_some() || tight.held().is_none() {
                bad.push(format!("not what this test is about: {say}"));
            }
            // (a thousandth of a per cent and a thousandth of a degree are a twentieth of a pixel at the edge of 4K)
            if off[0] > 0.001 || off[1] > 0.001 {
                bad.push(format!("breathes: {say}"));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    /// World -> screen: an intended move plus hand shake, centered coordinates (heights).
    fn hand(pan: f64, amount: f64) -> impl Fn(f64) -> Mat3 + Clone {
        let (x, y, r, z) = (shake(1, 0.05, 0.25), shake(2, 0.05, 0.25), shake(3, 0.05, 0.2), shake(4, 0.03, 0.1));
        move |t| {
            Pose {
                pos: [pan * t + 0.012 * amount * x(t), 0.010 * amount * y(t)],
                scale: 1.0 + 0.003 * amount * z(t),
                rotation: 0.006 * amount * r(t),
                ..Default::default()
            }
            .matrix([0.0; 2])
        }
    }
    const PROBES: [P2; 5] = [[0.0, 0.0], [-0.6, -0.35], [0.6, -0.35], [-0.6, 0.35], [0.6, 0.35]];
    /// Output position -> world, per frame and probe.
    fn seen(s: &Stabilization, f: &impl Fn(f64) -> Mat3) -> Vec<[P2; 5]> {
        (0..N)
            .map(|i| {
                let m = compose(&inverse(&f(i as f64)), &s.centered(i, 1.0, 1.0));
                PROBES.map(|p| apply(&m, p))
            })
            .collect()
    }
    fn plain(f: &impl Fn(f64) -> Mat3) -> Vec<[P2; 5]> {
        (0..N)
            .map(|i| {
                let m = inverse(&f(i as f64));
                PROBES.map(|p| apply(&m, p))
            })
            .collect()
    }
    /// RMS of what is faster than about half a second.
    fn jitter(v: &[[P2; 5]]) -> f64 {
        let (r, mut s, mut n) = (12i64, 0.0, 0);
        for i in r..v.len() as i64 - r {
            for p in 0..5 {
                for c in 0..2 {
                    let w: Vec<(f64, f64)> =
                        (-r..=r).map(|k| ((-0.5 * (k as f64 / 5.0).powi(2)).exp(), v[(i + k) as usize][p][c])).collect();
                    let mean = w.iter().map(|w| w.0 * w.1).sum::<f64>() / w.iter().map(|w| w.0).sum::<f64>();
                    s += (v[i as usize][p][c] - mean).powi(2);
                    n += 1;
                }
            }
        }
        (s / n as f64).sqrt()
    }
    fn no_border(s: &Stabilization) {
        for i in 0..N as i64 {
            let m = s.transform_at(i);
            for c in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
                let p = apply(&m, c);
                assert!(p.iter().all(|v| (-1e-6..=1.0 + 1e-6).contains(v)), "frame {i}: {p:?}");
            }
        }
    }
    #[test]
    fn every_mode_removes_shake_and_never_shows_a_border() {
        for (pan, amount) in [(0.0, 1.0), (0.004, 1.0), (0.012, 1.5)] {
            let f = hand(pan, amount);
            let before = jitter(&plain(&f));
            for (method, most) in [(Method::Cinematic, 0.05), (Method::Gaussian { seconds: 0.5 }, 0.12)] {
                let s =
                    Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, Model::Similarity), Settings { method, ..Default::default() })
                        .unwrap();
                let after = jitter(&seen(&s, &f));
                assert!(after < before * most, "{method:?} pan {pan}: {after} of {before} = {:.3}", after / before);
                assert!(s.auto_zoom(0, 1.0) <= 1.2 + 1e-6 && s.auto_zoom(0, 0.0) == 1.0, "{method:?} {}", s.auto_zoom(0, 1.0));
                no_border(&s);
                let (b, a) = s.shake();
                assert!(b > 1.0 && (a as f64) < b as f64 * most * 1.5, "{method:?} pan {pan}: shake {b} -> {a}");
                let id = s.transform(50, 0.0, 0.0);
                assert!(id.0.iter().zip(Mat3::ID.0).all(|(a, b)| (a - b).abs() < 1e-12));
            }
        }
    }
    #[test]
    fn a_move_towards_something_stays_one_and_the_crop_is_what_was_asked_for() {
        // 40 % closer within the shot
        let f = hand(0.0, 1.0);
        let g = move |t: f64| compose(&similarity(1.0 + 0.4 * t / N as f64, 0.0, [0.0; 2]), &f(t));
        for max_zoom in [1.1, 1.2] {
            let set = Settings { max_zoom, ..Default::default() };
            let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&g, Model::Similarity), set).unwrap();
            no_border(&s);
            let most = (0..N as i64).map(|i| s.enlargement(i)).fold(0.0, f64::max);
            assert!(most < max_zoom * 1.025, "{max_zoom}: enlarged {most}");
            // size of what is shown, over time: as shot, but for the trembling
            let size = |i: usize| {
                let m = compose(&inverse(&g(i as f64)), &s.centered(i, 1.0, 1.0)).0;
                (m[0] * m[4] - m[1] * m[3]).abs().sqrt()
            };
            let all: Vec<f64> = (0..N).map(size).collect();
            assert!((all[0] / all[N - 1] - 1.4).abs() < 0.07, "{}", all[0] / all[N - 1]);
            assert!(all.windows(3).all(|w| (w[2] - 2.0 * w[1] + w[0]).abs() < 4e-4), "its speed jumps");
        }
    }
    /// Hand-held cameras over `N` frames at 30 fps: what they roll on purpose (radians; evenly over the shot, or eased over `secs` in its middle), and all
    /// they do. World -> screen.
    fn walk(roll: f64, trembling: f64, seed: u64, secs: f64) -> (impl Fn(f64) -> f64 + Clone, impl Fn(f64) -> Mat3 + Clone) {
        let slow = move |t: f64| {
            let k = ((t / 30.0 - 4.0) / secs + 0.5).clamp(0.0, 1.0);
            roll * if secs >= 8.0 { t / (N - 1) as f64 } else { k * k * (3.0 - 2.0 * k) }
        };
        // a hand sways below a hertz and trembles up to seven; every step (1.95 a second) jolts it
        let s = seed * 20;
        let (sx, sy, sr) = (shake(s + 11, 0.012, 0.04), shake(s + 12, 0.012, 0.04), shake(s + 13, 0.012, 0.04));
        let (x, y, r, z) = (shake(s + 1, 0.05, 0.25), shake(s + 2, 0.05, 0.25), shake(s + 3, 0.05, 0.2), shake(s + 4, 0.03, 0.1));
        let all = move |t: f64| {
            let step = (t / 30.0 * 1.95).fract();
            let jolt = (-step * 9.0).exp() * (step * 26.0).sin();
            Pose {
                pos: [trembling * (0.010 * sx(t) + 0.006 * x(t)), trembling * (0.008 * sy(t) + 0.006 * y(t) + 0.010 * jolt)],
                scale: (1.0 + 0.1 * t / N as f64) * (1.0 + 0.002 * trembling * z(t)),
                rotation: slow(t) + trembling * (0.006 * sr(t) + 0.003 * r(t)),
                ..Default::default()
            }
            .matrix([0.0; 2])
        };
        (slow, all)
    }
    struct Level {
        /// Roll of the steadied picture less the slow roll, degrees: least and most.
        off: [f64; 2],
        /// Share of the slow roll that is left.
        kept: f64,
        enlarged: f64,
        /// Jitter left, 95th percentile over the frames, as a share.
        left: f64,
    }
    fn level(roll: f64, trembling: f64, seed: u64, secs: f64, set: Settings) -> Level {
        let (slow, f) = walk(roll, trembling, seed, secs);
        let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, Model::Similarity), set).unwrap();
        no_border(&s);
        let angle = |m: &Mat3| m.0[3].atan2(m.0[0]);
        let shown: Vec<f64> = (0..N).map(|i| -angle(&compose(&inverse(&f(i as f64)), &s.centered(i, 1.0, 1.0)))).collect();
        let off: Vec<f64> = (0..N).map(|i| (shown[i] - slow(i as f64)).to_degrees()).collect();
        // frame by frame, what is faster than half a second
        let fast = |v: &[[P2; 5]]| -> f64 {
            let (r, mut all) = (12i64, vec![]);
            for i in r..N as i64 - r {
                let mut e = 0.0;
                for p in 0..5 {
                    for c in 0..2 {
                        let w: Vec<(f64, f64)> =
                            (-r..=r).map(|k| ((-0.5 * (k as f64 / 5.0).powi(2)).exp(), v[(i + k) as usize][p][c])).collect();
                        let mean = w.iter().map(|w| w.0 * w.1).sum::<f64>() / w.iter().map(|w| w.0).sum::<f64>();
                        e += (v[i as usize][p][c] - mean).powi(2) / 10.0;
                    }
                }
                all.push(e.sqrt())
            }
            all.sort_by(f64::total_cmp);
            all[(all.len() - 1) * 95 / 100]
        };
        Level {
            off: [off.iter().cloned().fold(f64::MAX, f64::min), off.iter().cloned().fold(f64::MIN, f64::max)],
            kept: if roll == 0.0 { 1.0 } else { (shown[N - 1] - shown[0]) / roll },
            enlarged: (0..N as i64).map(|i| s.enlargement(i)).fold(0.0, f64::max),
            left: fast(&seen(&s, &f)) / fast(&plain(&f)),
        }
    }
    #[test]
    fn the_horizon_stays_level_and_a_roll_that_was_meant_stays() {
        let ten = 10f64.to_radians();
        for (name, roll, trembling, secs) in [
            ("a walk", 0.0, 1.0, 8.0),
            ("a roll of 10 degrees in 8 s", ten, 0.3, 8.0),
            ("strong shake and the roll", ten, 2.0, 8.0),
            ("strong shake", 0.0, 2.0, 8.0),
            ("a roll eased in 4 s", ten, 0.5, 4.0),
            ("a roll eased in 2 s", ten, 0.5, 2.0),
        ] {
            let v: Vec<Level> = (0..8).map(|seed| level(roll, trembling, seed, secs, Settings::default())).collect();
            let most = |f: fn(&Level) -> f64| v.iter().map(f).fold(f64::MIN, f64::max);
            let (low, high, kept) = (-most(|x| -x.off[0]), most(|x| x.off[1]), -most(|x| -x.kept));
            let (enlarged, left) = (most(|x| x.enlarged), most(|x| x.left));
            let say = format!(
                "{name}: roll off by {low:+.2}..{high:+.2}, {:.0} % kept, enlarged {enlarged:.3}, {:.1} % jitter left",
                kept * 100.0,
                left * 100.0
            );
            println!("{say}");
            // while a roll is eased its middle comes a little earlier or later
            let limit = if secs < 8.0 { 2.5 } else { 0.5 };
            assert!(low > -limit && high < limit, "{say}");
            assert!(kept >= 0.8 && most(|x| x.kept) < 1.15, "{say}");
            assert!(enlarged < 1.2 * 1.025, "{say}");
            assert!(left < if secs < 8.0 { 0.10 } else { 0.05 }, "{say}");
        }
    }
    #[test]
    fn lock_stands_still_when_the_crop_allows_it() {
        let f = hand(0.0, 1.0);
        let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, Model::Similarity), Settings { lock: true, ..Default::default() })
            .unwrap();
        let v = seen(&s, &f);
        let spread = (0..5).map(|p| (0..N).map(|i| dist(v[i][p], v[0][p])).fold(0.0, f64::max)).fold(0.0, f64::max);
        assert!(spread * 1080.0 < 0.01, "{} px", spread * 1080.0);
        // a camera that pans away cannot be locked: it is held piecewise, without borders
        let f = hand(0.01, 1.0);
        let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, Model::Similarity), Settings { lock: true, ..Default::default() })
            .unwrap();
        no_border(&s);
    }
    #[test]
    fn translation_keeps_angles_and_perspective_takes_out_wobble() {
        let f = hand(0.002, 1.0);
        let s = Stabilization::new(
            7,
            0,
            FrameRate::new(30, 1),
            path(&f, Model::Similarity),
            Settings { model: Model::Translation, ..Default::default() },
        )
        .unwrap();
        assert!(s.pull.iter().all(|m| m.0[0] == 1.0 && m.0[1] == 0.0));
        no_border(&s);
        let (a, b) = (shake(8, 0.05, 0.2), shake(9, 0.05, 0.2));
        let g = move |t: f64| {
            compose(
                &Pose { shear: [0.006 * a(t), 0.006 * b(t)], persp: [0.012 * b(t), 0.012 * a(t)], ..Default::default() }.matrix([0.0; 2]),
                &f(t),
            )
        };
        let p = path(&g, Model::Perspective);
        let plain_model = Stabilization::new(7, 0, FrameRate::new(30, 1), p.clone(), Settings::default()).unwrap();
        let full =
            Stabilization::new(7, 0, FrameRate::new(30, 1), p, Settings { model: Model::Perspective, ..Default::default() }).unwrap();
        let (x, y) = (jitter(&seen(&plain_model, &g)), jitter(&seen(&full, &g)));
        assert!(y < x * 0.35, "{y} {x}");
        no_border(&full);
        // not measured, not offered
        let sim = path(&hand(0.0, 1.0), Model::Similarity);
        assert!(
            Stabilization::new(7, 0, FrameRate::new(30, 1), sim, Settings { model: Model::Perspective, ..Default::default() }).is_err()
        );
    }
    /// Nine tenths of the shake of its kind and more go in every mode, and no border is shown.
    #[test]
    fn each_mode_takes_out_nine_tenths_of_its_shake() {
        let (x, y, a, b) = (shake(1, 0.05, 0.25), shake(2, 0.05, 0.25), shake(8, 0.05, 0.2), shake(9, 0.05, 0.2));
        let shift = move |t: f64| Pose { pos: [0.004 * t + 0.012 * x(t), 0.010 * y(t)], ..Default::default() }.matrix([0.0; 2]);
        let turn = hand(0.004, 1.0);
        let f = turn.clone();
        let lean = move |t: f64| compose(&Pose { shear: [0.006 * a(t), 0.006 * b(t)], persp: [0.012 * b(t), 0.012 * a(t)], ..Default::default() }.matrix([0.0; 2]), &f(t));
        let left = |f: &dyn Fn(f64) -> Mat3, model: Model| {
            let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, model), Settings { model, ..Default::default() }).unwrap();
            no_border(&s);
            jitter(&seen(&s, &f)) / jitter(&plain(&f))
        };
        let got = [left(&shift, Model::Translation), left(&shift, Model::Similarity), left(&turn, Model::Similarity), left(&turn, Model::Perspective), left(&lean, Model::Perspective)];
        println!("left of the shake: {got:.3?}");
        assert!(got.iter().all(|x| *x <= 0.1), "{got:?}");
        // and a kind that a mode does not correct stays: they are no names for the same
        assert!(left(&turn, Model::Translation) > 0.1 && left(&lean, Model::Similarity) > 2.0 * got[4], "{} {}", left(&turn, Model::Translation), left(&lean, Model::Similarity));
    }
    /// Smoothness: the longer the time, the less is left of a slow sway. Strength: in between what is shot and what is steady.
    #[test]
    fn a_longer_time_is_smoother_and_more_strength_takes_out_more() {
        let f = move |t: f64| Pose { pos: [0.02 * (t * 0.12).sin(), 0.012 * (t * 0.17).cos()], ..Default::default() }.matrix([0.0; 2]);
        let sway = |v: &[[P2; 5]]| {
            let mean = |c: usize| v.iter().map(|x| x[0][c]).sum::<f64>() / v.len() as f64;
            (v.iter().map(|x| (x[0][0] - mean(0)).powi(2) + (x[0][1] - mean(1)).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
        };
        let before = sway(&plain(&f));
        let of = |seconds: f64| {
            let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, Model::Similarity), Settings { method: Method::Gaussian { seconds }, ..Default::default() }).unwrap();
            no_border(&s);
            sway(&seen(&s, &f)) / before
        };
        let got = [0.1, 0.4, 1.0, 2.5].map(of);
        println!("left of the sway: {got:.3?}");
        assert!(got.windows(2).all(|w| w[1] < w[0] * 0.9) && got[0] > 0.8, "{got:?}");
        let g = hand(0.0, 1.0);
        let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&g, Model::Similarity), Settings::default()).unwrap();
        let before = jitter(&plain(&g));
        let by = |k: f64| {
            let v: Vec<[P2; 5]> = (0..N).map(|i| { let m = compose(&inverse(&g(i as f64)), &s.centered(i, k, 1.0)); PROBES.map(|p| apply(&m, p)) }).collect();
            jitter(&v) / before
        };
        let got = [0.0, 0.25, 0.5, 0.75, 1.0].map(by);
        println!("left by strength: {got:.3?}");
        assert!((got[0] - 1.0).abs() < 0.02 && got.windows(2).all(|w| w[1] < w[0] - 0.15), "{got:?}");
    }
    #[test]
    fn adaptive_zoom_is_never_larger_than_needed_by_the_static_one() {
        let f = hand(0.0, 1.0);
        // shake only in the second half
        let g = move |t: f64| if t < 100.0 { f(0.0) } else { f(t - 100.0) };
        let mut s = Stabilization::new(
            7,
            0,
            FrameRate::new(30, 1),
            path(&g, Model::Similarity),
            Settings { zoom: ZoomMode::Adaptive, ..Default::default() },
        )
        .unwrap();
        no_border(&s);
        let z: Vec<f64> = (0..N as i64).map(|i| s.auto_zoom(i, 1.0)).collect();
        assert!(z.windows(2).all(|w| (w[1] - w[0]).abs() < 0.004));
        let top = z.iter().cloned().fold(0.0, f64::max);
        s = s.with(Settings::default()).unwrap();
        assert!(top <= s.auto_zoom(0, 1.0) + 1e-6);
    }
    #[test]
    fn files_round_trip_and_damage_is_noticed() {
        let mut p = path(&hand(0.004, 1.0), Model::Similarity);
        p.motion[100].cut = true;
        p.readout = 0.4;
        let s = Stabilization::new(0xfedc_ba98_7654_3210, 2, FrameRate::new(30000, 1001), p, Settings::default()).unwrap();
        let d = s.to_bytes();
        assert!(d.len() < 400 + N * 66);
        let t = Stabilization::from_bytes(&d).unwrap();
        assert_eq!(
            (t.fingerprint, t.stream, t.rate, t.path.first, t.path.shots(), t.settings),
            (s.fingerprint, 2, s.rate, 0, vec![(0, 100), (100, N)], s.settings)
        );
        for i in [0, 57, 239] {
            let (a, b) = (s.transform_at(i), t.transform_at(i));
            assert!(a.0.iter().zip(b.0).all(|(x, y)| (x - y).abs() < 1e-6));
            assert_eq!(s.rows(i, 1.0, 0.0, 5).len(), 5);
        }
        // same input, same bytes
        assert_eq!(d, s.clone().to_bytes());
        // what an older solver found is solved again
        let json = u32::from_le_bytes(d[8..12].try_into().unwrap()) as usize;
        let text = String::from_utf8(d[12..12 + json].to_vec()).unwrap().replace(&format!("\"solver\":{SOLVER}"), "\"solver\":1");
        let mut old = d[..d.len() - 8].to_vec();
        old.splice(12..12 + json, text.into_bytes());
        // a shift of one frame that nobody asked for
        let at = old.len() - 66 * 100 + 34 + 8;
        old[at..at + 4].copy_from_slice(&0.3f32.to_le_bytes());
        old.extend(hash64(&old, 1).to_le_bytes());
        assert_eq!(Stabilization::from_bytes(&old).unwrap().transform_at(N as i64 - 100), t.transform_at(N as i64 - 100));
        for k in [3, 20, 400, d.len() - 1] {
            let mut bad = d.clone();
            bad[k] ^= 0x40;
            assert!(Stabilization::from_bytes(&bad).is_err(), "{k}");
        }
        assert!(Stabilization::from_bytes(&d[..d.len() / 2]).is_err() && Stabilization::from_bytes(b"").is_err());
        let dir = std::env::temp_dir().join(format!("pn-vision-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.pnstab");
        s.save(&f).unwrap();
        assert!(Stabilization::load(&f, s.fingerprint).is_ok());
        assert!(format!("{:#}", Stabilization::load(&f, 1).unwrap_err()).contains("other media"));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn partial_strength_never_shows_a_border_and_lookups_are_cheap() {
        let f = hand(0.004, 1.2);
        let s = Stabilization::new(7, 0, FrameRate::new(30, 1), path(&f, Model::Similarity), Settings::default()).unwrap();
        for k in 0..=50 {
            let strength = k as f64 / 50.0;
            for i in (0..N as i64).step_by(7) {
                let m = s.transform(i, strength, 0.0);
                for c in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
                    assert!(apply(&m, c).iter().all(|v| (-1e-6..=1.0 + 1e-6).contains(v)), "strength {strength} frame {i}");
                }
            }
        }
        let t = std::time::Instant::now();
        for i in 0..20_000 {
            std::hint::black_box(s.transform(i % N as i64, 0.8, 0.0));
        }
        assert!(t.elapsed().as_secs_f64() / 20_000.0 < 2e-5, "{:?} for 20000 lookups", t.elapsed());
    }
    #[test]
    fn rows_straighten_a_rolling_shutter() {
        let f = hand(0.0, 2.0);
        let mut p = path(&f, Model::Similarity);
        p.readout = 0.5;
        let s = Stabilization::new(7, 0, FrameRate::new(30, 1), p, Settings::default()).unwrap();
        assert!(s.rolling_shutter());
        for i in [60i64, 61, 120] {
            let m = s.transform_at(i);
            let rows = s.rows(i, 1.0, 0.0, 33);
            for uv in [[0.2, 0.1], [0.7, 0.5], [0.4, 0.95]] {
                // one fixed-point step, as the contract says
                let v = apply(&m, uv)[1].clamp(0.0, 1.0) * 32.0;
                let (k, t) = ((v as usize).min(31), v - (v as usize).min(31) as f64);
                let (p, q) = (apply(&rows[k], uv), apply(&rows[k + 1], uv));
                let got = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
                // truth: what the global-shutter frame shows here was captured when its row was read
                let gs = apply(&m, uv);
                let c = [(gs[0] - 0.5) * ASPECT, gs[1] - 0.5];
                let world = apply(&inverse(&f(i as f64)), c);
                let mut y = c[1];
                for _ in 0..20 {
                    y = apply(&f(i as f64 + 0.5 * y), world)[1];
                }
                let x = apply(&f(i as f64 + 0.5 * y), world);
                let want = [x[0] / ASPECT + 0.5, x[1] + 0.5];
                let bent = dist([(want[0] - gs[0]) * ASPECT, want[1] - gs[1]], [0.0; 2]) * 1080.0;
                let off = dist([(want[0] - got[0]) * ASPECT, want[1] - got[1]], [0.0; 2]) * 1080.0;
                assert!(off < 0.35 + bent * 0.12, "frame {i} {uv:?}: {off} px of {bent} px");
            }
        }
    }
}
