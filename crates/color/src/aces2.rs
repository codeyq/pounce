//! The output transform of ACES 2.0 (Academy Color Encoding System): scene light in AP1 -> light of a display, by the published algorithm.
//! Lightness, colourfulness and hue of a simplified CIECAM16 (Hellwig, Fairchild), the tone scale in lightness, chroma compressed towards
//! what the tone scale has left of it, and what the display cannot show brought inside along lines of one hue. Every constant and where it
//! comes from:  7.8; the numbers it is held to: tests/aces2.rs. Mirrored by `aces2_render` of color.metal.
use crate::matrix::*;
use crate::space::Gamut;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// Adapting luminance and background (nits, per cent) and the dim surround, c and Nc.
/// Source: CIECAM16 (Li and others 2017; CIE 248:2022, table of surrounds); which of them: ACES 2.0, Lib.Academy.OutputTransform (its viewing conditions).
const LA: f64 = 100.0;
const YB: f64 = 20.0;
const SURROUND: (f64, f64) = (0.59, 0.9);
/// The cones of CIECAM16 as primaries and white (xy). Source: ACES 2.0, Lib.Academy.OutputTransform (the matrix CAT16 of CIE 248:2022, written as xy).
const CONES: [Xy; 4] = [(0.8336, 0.1735), (2.3854, -1.4659), (0.087, -0.125), (0.333, 0.333)];
/// Of the response of the cones. Source: CIECAM16 (CIE 248:2022), its formula of the post-adaptation response.
const KNEE: f64 = 27.13;
const POWER: f64 = 0.42;
/// Lightness to the share of chroma: `1 / (c z)`.
fn model_gamma() -> f64 {
    1.0 / cz()
}
fn cz() -> f64 {
    SURROUND.0 * (1.48 + (YB / 100.0f64).sqrt())
}
/// Luminance level adaptation factor.
fn fl() -> f64 {
    let k = 1.0 / (5.0 * LA + 1.0);
    let k4 = k.powi(4);
    0.2 * k4 * (5.0 * LA) + 0.1 * (1.0 - k4).powi(2) * (5.0 * LA).cbrt()
}
fn cone(v: f64) -> f64 {
    let x = (fl() * v.abs() / 100.0).powf(POWER);
    (400.0 * x / (KNEE + x)).copysign(v)
}
fn cone_inv(v: f64) -> f64 {
    let a = v.abs().min(399.9999);
    (100.0 / fl() * (KNEE * a / (400.0 - a)).powf(1.0 / POWER)).copysign(v)
}
/// Luminance (nits) of a neutral -> lightness, and back.
fn lightness(y: f64) -> f64 {
    (100.0 * (cone(y).abs() / cone(100.0)).powf(cz())).copysign(y)
}
fn luminance(j: f64) -> f64 {
    cone_inv(cone(100.0) * (j.abs() / 100.0).powf(model_gamma())).copysign(j)
}

/// How the light of one RGB is seen: `[lightness, colourfulness, hue in degrees]`.
#[derive(Copy, Clone, Debug)]
struct Seen {
    /// Linear RGB (1 = 100 nits) -> cones that are adapted to its white in full, and back.
    cones: Mat3,
    back: Mat3,
}
impl Seen {
    fn new(g: Gamut) -> Seen {
        let sharp = rgb_to_xyz(CONES[0], CONES[1], CONES[2], CONES[3]).inverse();
        let m = sharp.mul(&g.to_xyz());
        let white = m.apply([1.0; 3]);
        let cones = Mat3::diag(100.0 / white[0], 100.0 / white[1], 100.0 / white[2]).mul(&m);
        Seen { cones, back: cones.inverse() }
    }
    fn of(&self, rgb: [f64; 3]) -> [f64; 3] {
        let [r, g, b] = self.cones.apply(rgb).map(cone);
        let (a, b, bright) = (r - 12.0 * g / 11.0 + b / 11.0, (r + g - 2.0 * b) / 9.0, 2.0 * r + g + 0.05 * b);
        let j = 100.0 * (bright / (3.05 * cone(100.0))).max(0.0).powf(cz());
        let m = if j == 0.0 { 0.0 } else { 43.0 * SURROUND.1 * a.hypot(b) };
        [j, m, b.atan2(a).to_degrees().rem_euclid(360.0)]
    }
    fn rgb(&self, [j, m, h]: [f64; 3]) -> [f64; 3] {
        let bright = 3.05 * cone(100.0) * (j.max(0.0) / 100.0).powf(model_gamma());
        let (k, t) = (m / (43.0 * SURROUND.1), h.to_radians());
        let (a, b) = (k * t.cos(), k * t.sin());
        let v = [460.0 * bright + 451.0 * a + 288.0 * b, 460.0 * bright - 891.0 * a - 261.0 * b, 460.0 * bright - 220.0 * a - 6300.0 * b];
        self.back.apply(v.map(|x| cone_inv(x / 1403.0)))
    }
}

/// Hues at which what a display can show is known.
pub const HUES: usize = 360;
/// Of the lines along which colours come inside. Source: ACES 2.0, Lib.Academy.OutputTransform (gamut compression).
const SMOOTH_CUSP: f64 = 0.12;
const SMOOTH_M: f64 = 0.27;
const CUSP_MID: f64 = 1.3;
const FOCUS_BLEND: f64 = 0.3;
const FOCUS_DISTANCE: f64 = 1.35;
const FOCUS_SCALING: f64 = 1.75;
const THRESHOLD: f64 = 0.75;
/// The edges of an RGB cube in the order of hues.
const CORNERS: [[f64; 3]; 6] = [[1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 1., 1.], [0., 0., 1.], [1., 0., 1.]];

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// What an output of ACES 2.0 is: a peak and the gamut that its colours stay in.
#[derive(Clone, Debug)]
pub struct Aces2 {
    pub peak: f64,
    pub limit: Gamut,
    scene: Seen,
    shown: Seen,
    /// The tone scale (that of `Tonescale::new`): g, t1, s2, m2.
    ts: [f64; 4],
    /// Light beyond which nothing is told apart (AP1).
    pub brightest: f64,
    /// Of the peak and of middle grey.
    j_max: f64,
    j_mid: f64,
    /// Of the chroma compression: power of the toe, saturation, its threshold, scale.
    compr: f64,
    sat: f64,
    sat_thr: f64,
    scale: f64,
    focus: f64,
    lower: f64,
    /// Colourfulness that AP1 reaches at the peak, by whole degrees of hue.
    reach: Vec<f64>,
    /// Hue, lightness and colourfulness of the most colourful light of the display, and 1 / the bend of its upper half.
    cusps: Vec<[f64; 4]>,
    rows: Vec<[f32; 4]>,
}
static MADE: LazyLock<Mutex<HashMap<(u64, u64), Arc<Aces2>>>> = LazyLock::new(Default::default);

/// Where a line of compression meets what: its start on the axis, its slope, where that of the cusp starts.
struct Line {
    at: f64,
    slope: f64,
    cusp: f64,
}
impl Aces2 {
    /// Made once for every output that is asked for.
    pub fn of(peak: f64, limit: Gamut) -> Arc<Aces2> {
        let key = (peak.to_bits(), limit.number());
        if let Some(a) = MADE.lock().unwrap().get(&key) {
            return a.clone();
        }
        let made = Arc::new(Aces2::new(peak, limit));
        let mut all = MADE.lock().unwrap();
        // a peak that is dragged leaves one for every step
        if all.len() >= 32 {
            all.clear()
        }
        all.entry(key).or_insert(made).clone()
    }
    fn new(peak: f64, limit: Gamut) -> Aces2 {
        let t = crate::drt::Tonescale::new(peak);
        let stops = (peak / 100.0).log10();
        // (source of the numbers here: ACES 2.0, Lib.Academy.Tonescale and, of the chroma compression, Lib.Academy.OutputTransform)
        let (nr, wg) = (100.0, 0.14);
        let mid = 10.013 / nr * (1.0 + (peak / 100.0).log2() * wg);
        let hit = 128.0 + 768.0 * ((peak / nr).ln() / 100f64.ln());
        let mut a = Aces2 {
            peak,
            limit,
            scene: Seen::new(Gamut::Ap1),
            shown: Seen::new(limit),
            ts: [t.g, t.t1, t.s2, t.m2],
            brightest: 8.0 * hit,
            j_max: lightness(peak),
            j_mid: lightness(mid * 100.0),
            compr: 2.4 + 2.4 * 3.3 * stops,
            sat: (1.3 - 1.3 * 0.69 * stops).max(0.2),
            sat_thr: 0.5 / peak,
            scale: (0.03379 * peak).powf(0.30596) - 0.45135,
            focus: FOCUS_DISTANCE + FOCUS_DISTANCE * FOCUS_SCALING * stops,
            lower: 1.14 + 0.07 * stops,
            reach: vec![],
            cusps: vec![],
            rows: vec![],
        };
        a.reach = (0..HUES).map(|h| a.reached(h as f64)).collect();
        a.cusps = a.hues().into_iter().map(|h| a.cusp_of(h)).collect();
        for i in 0..HUES {
            a.cusps[i][3] = 1.0 / a.bend_of(&a.cusps[i]);
        }
        a.rows = a.written();
        a
    }
    /// The most colourfulness of AP1 at the peak's lightness.
    fn reached(&self, h: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, 1300.0);
        for _ in 0..60 {
            let m = 0.5 * (lo + hi);
            if self.scene.rgb([self.j_max, m, h]).iter().any(|x| *x < 0.0) { hi = m } else { lo = m }
        }
        hi
    }
    /// Hues of the tables: every degree or nearly, so that the corners of what is shown and of AP1 are among them.
    fn hues(&self) -> Vec<f64> {
        let top = self.peak / 100.0;
        let mut corners: Vec<f64> = CORNERS.iter().map(|c| self.shown.of(c.map(|x| x * top))[2]).collect();
        for c in CORNERS {
            let (mut lo, mut hi) = (0.0, 1e6);
            for _ in 0..100 {
                let m = 0.5 * (lo + hi);
                if self.scene.of(c.map(|x| x * m))[0] < self.j_max { lo = m } else { hi = m }
            }
            corners.push(self.scene.of(c.map(|x| x * hi))[2]);
        }
        corners.sort_by(f64::total_cmp);
        corners.dedup();
        let mut places: Vec<usize> = vec![];
        let (mut last, mut least) = (usize::MAX, usize::from(corners[0] != 0.0));
        for (k, h) in corners.iter().enumerate() {
            let mut n = (h.round() as usize).clamp(least, HUES - 1);
            if n == last {
                // two corners at one degree: the one before goes back by one where there is room, else this one forward
                if k > 1 && places[k - 2] + 1 != places[k - 1] { places[k - 1] -= 1 } else { n += 1 }
            }
            places.push(n.min(HUES - 1));
            (last, least) = (n, n);
        }
        let mut out = Vec::with_capacity(HUES);
        let mut part = |n: usize, from: f64, to: f64| (0..n).for_each(|i| out.push(from + i as f64 * (to - from) / n as f64));
        part(places[0], 0.0, corners[0]);
        for k in 1..corners.len() {
            part(places[k] - places[k - 1], corners[k - 1], corners[k]);
        }
        part(HUES - places[corners.len() - 1], corners[corners.len() - 1], 360.0);
        out
    }
    /// Hue, lightness and colourfulness of the most colourful light of a hue: it lies on the edges of the cube that touch neither black nor white.
    fn cusp_of(&self, h: f64) -> [f64; 4] {
        let top = self.peak / 100.0;
        let edge = |k: usize, t: f64| self.shown.of(std::array::from_fn(|i| lerp(CORNERS[k][i], CORNERS[(k + 1) % 6][i], t) * top));
        for k in 0..6 {
            let from = edge(k, 0.0)[2];
            let (span, off) = ((edge(k, 1.0)[2] - from).rem_euclid(360.0), (h - from).rem_euclid(360.0));
            if off > span {
                continue;
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..60 {
                let m = 0.5 * (lo + hi);
                let o = (edge(k, m)[2] - from).rem_euclid(360.0);
                // (a hair behind where the edge begins is not a whole turn)
                let o = if o > span + 1.0 { o - 360.0 } else { o };
                if o < off { lo = m } else { hi = m }
            }
            let [j, m, _] = edge(k, hi);
            return [h, j, m * (1.0 + SMOOTH_M * SMOOTH_CUSP), 0.0];
        }
        unreachable!("the edges go all round")
    }
    /// The bend of the upper half of what is shown of a hue: the least at which the way to white lies outside, at five places of it.
    fn bend_of(&self, c: &[f64; 4]) -> f64 {
        let [h, cj, cm, _] = *c;
        let focus = self.focus_j(cj);
        let lines = [0.01, 0.1, 0.5, 0.8, 0.99].map(|p| self.line(lerp(cj, self.j_max, p), cm, cj, cm, focus, None));
        let outside = |bend: f64| {
            lines.iter().all(|l| {
                let m = self.edge(l, cj, cm, 1.0 / bend);
                self.shown.rgb([l.at + l.slope * m, m, h]).iter().any(|x| *x > self.peak / 100.0)
            })
        };
        let (mut lo, mut hi) = (0.0, 0.4);
        while hi < 5.0 && !outside(hi) {
            (lo, hi) = (hi, hi + 0.4)
        }
        while hi - lo > 1e-5 {
            let m = 0.5 * (lo + hi);
            if outside(m) { hi = m } else { lo = m }
        }
        hi
    }
    fn focus_j(&self, cusp_j: f64) -> f64 {
        lerp(cusp_j, self.j_mid, (CUSP_MID - cusp_j / self.j_max).min(1.0))
    }
    /// How steep lines are: flatter near white.
    fn gain(&self, j: f64, cusp_j: f64) -> f64 {
        let from = lerp(cusp_j, self.j_max, FOCUS_BLEND);
        let more = if j > from { ((self.j_max - from) / (self.j_max - j).max(1e-4)).log10().powi(2) } else { 0.0 };
        self.j_max * self.focus * (1.0 + more)
    }
    /// Where on the axis the line through a colour begins.
    fn axis(&self, j: f64, m: f64, focus: f64, gain: f64) -> f64 {
        let a = m / (focus * gain);
        let (b, c) = if j < focus { (1.0 - m / gain, -j) } else { (-(1.0 + m / gain + self.j_max * m / (focus * gain)), self.j_max * m / gain + j) };
        let root = (b * b - 4.0 * a * c).sqrt();
        2.0 * c / if j < focus { -b - root } else { -b + root }
    }
    fn line(&self, j: f64, m: f64, cusp_j: f64, cusp_m: f64, focus: f64, gain: Option<f64>) -> Line {
        let gain = gain.unwrap_or_else(|| self.gain(j, cusp_j));
        let at = self.axis(j, m, focus, gain);
        let slope = if at < focus { at } else { self.j_max - at } * (at - focus) / (focus * gain);
        Line { at, slope, cusp: self.axis(cusp_j, cusp_m, focus, gain) }
    }
    /// Colourfulness at which a line meets the edge of what is shown.
    fn edge(&self, l: &Line, cusp_j: f64, cusp_m: f64, upper_inv: f64) -> f64 {
        let low = meets(l.at, l.slope, 1.0 / self.lower, cusp_j, cusp_m, l.cusp);
        let high = meets(self.j_max - l.at, -l.slope, upper_inv, self.j_max - cusp_j, cusp_m, self.j_max - l.cusp);
        let s = SMOOTH_CUSP * cusp_m;
        let h = (s - (low - high).abs()).max(0.0) / s;
        low.min(high) - h * h * h * s / 6.0
    }
    fn reach_at(&self, h: f64) -> f64 {
        let i = (h as usize).min(HUES - 1);
        lerp(self.reach[i], self.reach[(i + 1) % HUES], h - i as f64)
    }
    fn cusp_at(&self, h: f64) -> [f64; 3] {
        let i = self.cusps.partition_point(|c| c[0] <= h) - 1;
        let (a, b) = (&self.cusps[i], &self.cusps[(i + 1) % HUES]);
        let to = if i + 1 == HUES { b[0] + 360.0 } else { b[0] };
        let t = (h - a[0]) / (to - a[0]);
        [lerp(a[1], b[1], t), lerp(a[2], b[2], t), lerp(a[3], b[3], t)]
    }
    /// What chroma is measured against, by hue. Source: ACES 2.0, Lib.Academy.OutputTransform (the norm of the chroma compression).
    fn norm(&self, h: f64) -> f64 {
        let t = h.to_radians();
        (11.34072 * t.cos() + 16.46899 * (2.0 * t).cos() + 7.88380 * (3.0 * t).cos() + 14.66441 * t.sin() - 6.37224 * (2.0 * t).sin() + 9.19364 * (3.0 * t).sin() + 77.12896)
            * self.scale
    }
    /// Of the chroma compression at a lightness and a hue: limit and the two toes.
    fn toes(&self, j: f64, h: f64, norm: f64) -> (f64, [f64; 3], [f64; 3]) {
        let n = j / self.j_max;
        let rest = (1.0 - n).max(0.0);
        let limit = n.powf(model_gamma()) * self.reach_at(h) / norm;
        (limit, [limit - 0.001, rest * self.sat, (n * n + self.sat_thr).sqrt()], [limit, n * self.compr, rest])
    }
    /// Luminance (1 = 100 nits) of the scene -> that of the display.
    fn tone(&self, y: f64, contrast: f64) -> f64 {
        let [g, t1, s2, m2] = self.ts;
        let y = y.max(0.0);
        let y = if contrast == 1.0 { y } else { 0.18 * (y / 0.18).powf(contrast) };
        let f = m2 * (y / (y + s2)).powf(g);
        f * f / (f + t1)
    }
    fn tone_inv(&self, v: f64, contrast: f64) -> f64 {
        let [g, t1, s2, m2] = self.ts;
        let v = v.clamp(0.0, self.peak / 100.0);
        let h = (v + (v * (4.0 * t1 + v)).sqrt()) / 2.0;
        if h <= 0.0 {
            return 0.0;
        }
        let y = s2 / ((m2 / h).powf(1.0 / g) - 1.0);
        if contrast == 1.0 { y } else { 0.18 * (y / 0.18).powf(1.0 / contrast) }
    }
    /// Linear AP1 -> linear RGB of the gamut it is limited to, 1 = 100 nits, as the algorithm leaves it (a display clips what is beyond).
    pub fn forward(&self, ap1: [f64; 3], contrast: f64) -> [f64; 3] {
        self.shown.rgb(self.mapped(self.toned(self.scene.of(ap1.map(|x| x.clamp(0.0, self.brightest))), contrast)))
    }
    /// Tone scale and chroma compression.
    fn toned(&self, [j, m, h]: [f64; 3], contrast: f64) -> [f64; 3] {
        let to = lightness(self.tone(luminance(j) / 100.0, contrast) * 100.0);
        if m == 0.0 || j <= 0.0 || to <= 0.0 {
            return [to, 0.0, h];
        }
        let norm = self.norm(h);
        let (limit, a, b) = self.toes(to, h, norm);
        let x = m * (to / j).powf(model_gamma()) / norm;
        let x = limit - toe(limit - x, a);
        [to, toe(x, b) * norm, h]
    }
    fn toned_inv(&self, [j, m, h]: [f64; 3], contrast: f64) -> [f64; 3] {
        let to = lightness(self.tone_inv(luminance(j) / 100.0, contrast) * 100.0);
        if m == 0.0 || j <= 0.0 {
            return [to, 0.0, h];
        }
        let norm = self.norm(h);
        let (limit, a, b) = self.toes(j, h, norm);
        let x = limit - toe_inv(limit - toe_inv(m / norm, b), a);
        [to, x * norm * (to / j).powf(model_gamma()), h]
    }
    /// Into the gamut.
    fn mapped(&self, [j, m, h]: [f64; 3]) -> [f64; 3] {
        if j <= 0.0 {
            return [0.0, 0.0, h];
        }
        if m <= 0.0 || j > self.j_max {
            return [j, 0.0, h];
        }
        self.moved([j, m, h], None, false)
    }
    fn mapped_inv(&self, v: [f64; 3]) -> [f64; 3] {
        let [j, m, h] = v;
        if j <= 0.0 || m <= 0.0 || j > self.j_max {
            return [j.max(0.0), m.max(0.0), h];
        }
        // the line is that of the colour that came here: from the one of this one on, until it stays
        let cusp = self.cusp_at(h);
        let mut from = j;
        for _ in 0..40 {
            let o = self.moved(v, Some(self.gain(from, cusp[0])), true);
            if (o[0] - from).abs() < 1e-10 || from <= lerp(cusp[0], self.j_max, FOCUS_BLEND) && o[0] <= lerp(cusp[0], self.j_max, FOCUS_BLEND) {
                return o;
            }
            from = o[0];
        }
        self.moved(v, Some(self.gain(from, cusp[0])), true)
    }
    fn moved(&self, [j, m, h]: [f64; 3], gain: Option<f64>, back: bool) -> [f64; 3] {
        let [cj, cm, upper] = self.cusp_at(h);
        let l = self.line(j, m, cj, cm, self.focus_j(cj), gain);
        let edge = self.edge(&l, cj, cm, upper);
        if edge <= 0.0 {
            return [j, 0.0, h];
        }
        let reach = meets(l.at, l.slope, model_gamma(), self.j_max, self.reach_at(h), self.j_max);
        let share = (edge / reach).max(THRESHOLD);
        let from = share * edge;
        let to = if m <= from || share >= 1.0 {
            m
        } else {
            // all / (all / (edge - from) - 1), with no difference of two numbers that are nearly one in it (color.metal)
            let all = reach - from;
            let scale = all * if share > THRESHOLD { edge / reach } else { (1.0 - THRESHOLD) * edge / (reach - edge) };
            let x = (m - from) / scale;
            // (back: what lies on the limit of the curve or beyond it comes from nowhere)
            if back { from + scale * x / (1.0 - x.min(0.999)) } else { from + scale * x / (1.0 + x) }
        };
        [l.at + to * l.slope, to, h]
    }
    /// Linear RGB of the gamut it is limited to (1 = 100 nits) -> the light of the scene in AP1 that becomes it.
    pub fn inverse(&self, rgb: [f64; 3], contrast: f64) -> [f64; 3] {
        let v = self.shown.of(rgb.map(|x| x.clamp(0.0, self.peak / 100.0)));
        self.scene.rgb(self.toned_inv(self.mapped_inv(v), contrast))
    }
    /// What the shader reads (`aces2_render` of color.metal): numbers, matrices, then a row for every degree and for every hue of the tables.
    pub fn rows(&self) -> &[[f32; 4]] {
        &self.rows
    }
    fn written(&self) -> Vec<[f32; 4]> {
        let mut o: Vec<[f64; 4]> = vec![
            [self.j_max, self.j_mid, 1.0 / self.lower, self.focus * self.j_max],
            [self.compr, self.sat, self.sat_thr, self.scale],
            self.ts,
            [self.brightest, self.peak / 100.0, fl(), cone(100.0)],
        ];
        for m in [&self.scene.cones, &self.shown.back, &self.shown.cones, &self.scene.back] {
            o.extend((0..3).map(|i| {
                let r = m.row(i);
                [r[0], r[1], r[2], 0.0]
            }));
        }
        assert_eq!(o.len(), HEAD);
        o.extend((0..HUES).map(|i| {
            let first = self.cusps.partition_point(|c| c[0] <= i as f64) - 1;
            [self.reach[i], self.reach[(i + 1) % HUES], first as f64, 0.0]
        }));
        o.extend(&self.cusps);
        let [h, j, m, u] = self.cusps[0];
        o.push([h + 360.0, j, m, u]);
        o.iter().map(|r| r.map(|x| x as f32)).collect()
    }
}
/// Rows in front of the tables.
pub const HEAD: usize = 16;
/// Colourfulness at which the line from `at` on the axis meets a boundary that goes to (`j`, `m`) as a power: the way there is taken as straight, from
/// where the power would start (`of`: where it is right).
fn meets(at: f64, slope: f64, power: f64, j: f64, m: f64, of: f64) -> f64 {
    of * (at / of).max(0.0).powf(power) * m / (j - slope * m)
}
fn toe(x: f64, [limit, k1, k2]: [f64; 3]) -> f64 {
    if x > limit {
        return x;
    }
    let k2 = k2.max(0.001);
    let k1 = (k1 * k1 + k2 * k2).sqrt();
    let k3 = (limit + k1) / (limit + k2);
    let b = k3 * x - k1;
    0.5 * (b + (b * b + 4.0 * k2 * k3 * x).sqrt())
}
fn toe_inv(x: f64, [limit, k1, k2]: [f64; 3]) -> f64 {
    if x > limit {
        return x;
    }
    let k2 = k2.max(0.001);
    let k1 = (k1 * k1 + k2 * k2).sqrt();
    let k3 = (limit + k1) / (limit + k2);
    (x * x + k1 * x) / (k3 * (x + k2))
}
