//! The eyedropper of the qualifier: what is picked in the picture that reaches a node becomes its key. One implementation for the window and for
//! `grade(op=pick)`.
use crate::part::{Part, fit, graph_input, part};
use crate::tools::{params, with};
use crate::*;
use pn_color::{ColorSpace, Mat3, Transfer};
use pn_engine::Engine;
use pn_model::edit as ed;
use pn_model::params::num;
use pn_render::identity::Key;
use pn_render::{Plan, RenderOpts};
use serde_json::Map;
use std::collections::VecDeque;

// ------------------------------------------------------------------ colours
/// What a key sees of a pixel.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct KeyColor {
    pub rgb: [f32; 3],
    pub h: f32,
    pub s: f32,
    pub l: f32,
}
pub const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
pub fn luma(c: [f32; 3]) -> f32 {
    c[0] * LUMA[0] + c[1] * LUMA[1] + c[2] * LUMA[2]
}
/// HSV as the shader computes it.
pub fn rgb_to_hsv(c: [f32; 3]) -> [f32; 3] {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    let h = if d < 1e-9 {
        0.0
    } else if mx == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0) / 6.0
    } else if mx == c[1] {
        ((c[2] - c[0]) / d + 2.0) / 6.0
    } else {
        ((c[0] - c[1]) / d + 4.0) / 6.0
    };
    [h, if mx > 1e-9 { d / mx } else { 0.0 }, mx]
}
/// Mirror of `key_color` in layer.metal: roughly what the viewer sees, so that keys behave the same in every node space.
pub fn key_color(sp: ColorSpace, to_key: &Mat3, c: [f32; 3]) -> KeyColor {
    let rgb = if display(sp) {
        c.map(|v| v.clamp(0.0, 1.0))
    } else {
        let l = to_key.apply(c.map(|v| sp.tf.decode(v as f64)));
        l.map(|v| {
            let v = v.max(0.0) * 1.6;
            ((v / (v + 0.8) * 1.35).clamp(0.0, 1.0)).powf(0.4545) as f32
        })
    };
    key_of(rgb, rgb, luma(rgb))
}
fn display(sp: ColorSpace) -> bool {
    matches!(sp.tf, Transfer::Gamma22 | Transfer::Gamma24 | Transfer::Gamma26 | Transfer::Srgb | Transfer::Rec709Oetf)
}
/// The same as curves of hue of a photograph see it (`hue_bright` of a node): hue and saturation are those that the colour has in the shade (`bright_hsv` in layer.metal).
pub fn key_bright(sp: ColorSpace, to_key: &Mat3, c: [f32; 3]) -> KeyColor {
    let k = key_color(sp, to_key, c);
    let l = to_key.apply(c.map(|v| sp.tf.decode(v as f64)));
    let top = l[0].max(l[1]).max(l[2]);
    if display(sp) || top <= 0.0 {
        return k;
    }
    // (what a display cannot show comes near to what it can)
    let hue = l.map(|v| {
        let d = 1.0 - v / top;
        (if d > 0.8 { 0.2 * ((0.8 - d) * 5.0).exp() } else { 1.0 - d }).powf(0.4545) as f32
    });
    key_of(k.rgb, hue, k.l)
}
/// `hue`: what its hue and saturation are told from.
fn key_of(rgb: [f32; 3], hue: [f32; 3], l: f32) -> KeyColor {
    let h = rgb_to_hsv(hue);
    // (a black that is one by a step of 8 bits has no hue)
    let x = ((rgb[0].max(rgb[1]).max(rgb[2]) * 255.0 - 1.0) as f64).clamp(0.0, 1.0) as f32;
    KeyColor { rgb, h: h[0], s: h[1] * x * x * (3.0 - 2.0 * x), l }
}
/// What the key of a photograph sees of a pixel, which goes by the picture as it is seen (`qual_seen` of a node).
pub fn key_seen(by: &pn_render::keyed::Keyed, c: [f32; 3]) -> KeyColor {
    let rgb = by.code(c);
    key_of(rgb, rgb, pn_render::keyed::Keyed::light(rgb))
}

// ------------------------------------------------------------------ the picture
/// The picture that reaches a node, in the space its tools work in, with what is transparent.
pub struct Source {
    pub space: ColorSpace,
    pub to_key: Mat3,
    /// The node keys what is seen.
    pub seen: Option<pn_render::keyed::Keyed>,
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>,
}
impl Source {
    /// Mean of a square of pixels around a place in the frame (fractions).
    pub fn mean(&self, u: f32, v: f32, r: usize) -> [f32; 4] {
        mean(&self.px, (self.w, self.h), u, v, r)
    }
    pub fn key(&self, c: [f32; 4]) -> KeyColor {
        let c = [c[0], c[1], c[2]];
        self.seen.as_ref().map_or_else(|| key_color(self.space, &self.to_key, c), |s| key_seen(s, c))
    }
}
pub fn mean<const N: usize>(px: &[[f32; N]], (w, h): (usize, usize), u: f32, v: f32, r: usize) -> [f32; N] {
    let (x, y) = (((u * w as f32) as usize).min(w - 1), ((v * h as f32) as usize).min(h - 1));
    let (mut s, mut n) = ([0f64; N], 0.0);
    for yy in y.saturating_sub(r)..=(y + r).min(h - 1) {
        for xx in x.saturating_sub(r)..=(x + r).min(w - 1) {
            for (a, b) in s.iter_mut().zip(px[yy * w + xx]) {
                *a += b as f64
            }
            n += 1.0
        }
    }
    s.map(|x| (x / n) as f32)
}
/// Longest side of the picture that is sampled.
pub const SIDE: u32 = 640;
/// What reaches a node at a time. The last few are kept: a drag picks from the same one again and again.
pub fn source(e: &Engine, p: &ProjectRef, seq: &SequenceRef, owner: Id, node: Id, t: Time) -> Result<Arc<Source>> {
    static KEPT: Mutex<VecDeque<(Key, Arc<Source>)>> = Mutex::new(VecDeque::new());
    const KEEP: usize = 3;
    let (w, h) = fit(seq, SIDE, SIDE);
    let a = part(p, seq, owner, t, node, true, |g| graph_input(g, node)).context("there is no picture to pick from")?;
    let plan = plan(&a, w, h);
    // (the picture of a clip alone has no identity; what it is made of has one, and that is all there is in this plan)
    let mut made_of = plan.clone();
    made_of.opts.only = None;
    let key = made_of.identity().ok().map(|i| i.key);
    let seen = seen(p, seq, owner, node, &a);
    if let Some(s) = key.and_then(|k| KEPT.lock().iter().find(|x| x.0 == k && x.1.seen.is_some() == seen.is_some()).map(|x| x.1.clone())) {
        return Ok(s);
    }
    let pic = e.picture(&plan)?;
    pic.whole()?;
    let s = Arc::new(Source { space: a.space, to_key: a.to_key, seen, w: w as usize, h: h as usize, px: pic.image.px });
    if let Some(k) = key.filter(|_| pic.info.final_()) {
        let mut kept = KEPT.lock();
        kept.retain(|x| x.0 != k || x.1.seen.is_some() != s.seen.is_some());
        kept.push_front((k, s.clone()));
        kept.truncate(KEEP);
    }
    Ok(s)
}
/// A node of a photograph keys what is seen, unless it keyed otherwise before there was that (`edit::mutate_graph`).
fn seen(p: &ProjectRef, seq: &SequenceRef, owner: Id, node: Id, a: &Part) -> Option<pn_render::keyed::Keyed> {
    let s = schemas::node();
    let of = seq.album.then(|| ed::graph_of(p, seq.id, owner, node.into())).flatten();
    let is = |n: &Node, i: usize| n.params.b(s, i, Time::ZERO);
    let hues = |n: &Node| [&n.curves.hue_hue, &n.curves.hue_sat, &n.curves.hue_lum].iter().any(|c| !c.is_empty());
    let old = |n: &Node| is(n, schemas::np::QUAL_ON) && !is(n, schemas::np::QUAL_SEEN) || hues(n) && !is(n, schemas::np::HUE_BRIGHT);
    of.filter(|g| !g.node(node).is_some_and(old)).map(|_| pn_render::keyed::Keyed::new(a.space, a.made))
}
fn plan(a: &Part, w: u32, h: u32) -> Plan {
    Plan::build(&a.project, &a.seq, a.seq.rate.snap_down(a.t), &RenderOpts { transparent: true, ..a.opts(w, h) })
}

// ------------------------------------------------------------------ ranges
/// The ranges of all modes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Ranges {
    /// 0 HSL, 1 RGB, 2 luma.
    pub mode: usize,
    /// center, width, softness
    pub hue: [f32; 4],
    /// low, high, low softness, high softness
    pub sat: [f32; 4],
    pub lum: [f32; 4],
    pub rgb: [[f32; 4]; 3],
}
/// What a pick does to the key.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Pick {
    #[default]
    Replace,
    Add,
    Subtract,
}
impl Pick {
    pub const IDS: [&'static str; 3] = ["replace", "add", "subtract"];
    pub fn id(self) -> &'static str {
        Pick::IDS[self as usize]
    }
    fn of(s: &str) -> Option<Pick> {
        [Pick::Replace, Pick::Add, Pick::Subtract].into_iter().find(|p| p.id() == s)
    }
}
const SAT_M: f32 = 0.06;
const LUM_M: f32 = 0.08;
const HUE_M: f32 = 0.02;
fn round4(x: f32) -> f32 {
    (x * 10_000.0).round() / 10_000.0
}
fn span(v: impl Iterator<Item = f32>) -> (f32, f32) {
    v.fold((f32::MAX, f32::MIN), |a, x| (a.0.min(x), a.1.max(x)))
}
/// Smallest arc that holds all hues of colourful samples: (center, width).
fn hue_arc(k: &[KeyColor]) -> Option<(f32, f32)> {
    let mut h: Vec<f32> = k.iter().filter(|k| k.s > 0.03).map(|k| k.h).collect();
    if h.is_empty() {
        return None;
    }
    h.sort_by(f32::total_cmp);
    // the largest gap on the circle lies outside
    let n = h.len();
    let (mut gap, mut at) = (h[0] + 1.0 - h[n - 1], 0);
    for i in 1..n {
        if h[i] - h[i - 1] > gap {
            (gap, at) = (h[i] - h[i - 1], i);
        }
    }
    let lo = h[at];
    let w = 1.0 - gap;
    Some(((lo + w * 0.5).rem_euclid(1.0), w))
}
fn band(v: (f32, f32), m: f32, soft: f32) -> [f32; 4] {
    [(v.0 - m).clamp(0.0, 1.0), (v.1 + m).clamp(0.0, 1.0), soft, soft].map(round4)
}
impl Ranges {
    /// The key becomes these colours.
    pub fn replace(mut self, k: &[KeyColor]) -> Ranges {
        match hue_arc(k) {
            Some((c, w)) => self.hue = [round4(c), round4((w + 2.0 * HUE_M).min(1.0)), 0.05, 0.0],
            None => self.hue = [0.5, 1.0, 0.05, 0.0],
        }
        self.sat = band(span(k.iter().map(|k| k.s)), SAT_M, SAT_M);
        self.lum = band(span(k.iter().map(|k| k.l)), LUM_M, LUM_M);
        for c in 0..3 {
            self.rgb[c] = band(span(k.iter().map(|k| k.rgb[c])), SAT_M, SAT_M);
        }
        self
    }
    /// The key also holds these colours.
    pub fn grown(mut self, k: &[KeyColor]) -> Ranges {
        if let Some((c, w)) = hue_arc(k) {
            let (c0, w0) = (self.hue[0], self.hue[1]);
            let d = (c - c0 + 0.5).rem_euclid(1.0) - 0.5;
            let lo = (-w0 * 0.5).min(d - w * 0.5 - HUE_M);
            let hi = (w0 * 0.5).max(d + w * 0.5 + HUE_M);
            let nw = (hi - lo).min(1.0);
            (self.hue[0], self.hue[1]) = (round4((c0 + (lo + hi) * 0.5).rem_euclid(1.0)), round4(nw));
        }
        let grow = |r: &mut [f32; 4], v: (f32, f32), m: f32| {
            r[0] = round4(r[0].min(v.0 - m).clamp(0.0, 1.0));
            r[1] = round4(r[1].max(v.1 + m).clamp(0.0, 1.0));
        };
        grow(&mut self.sat, span(k.iter().map(|k| k.s)), SAT_M * 0.5);
        grow(&mut self.lum, span(k.iter().map(|k| k.l)), LUM_M * 0.5);
        for c in 0..3 {
            grow(&mut self.rgb[c], span(k.iter().map(|k| k.rgb[c])), SAT_M * 0.5);
        }
        self
    }
    /// The key no longer holds these colours: the one range that loses least is cut.
    pub fn remove(mut self, k: &[KeyColor]) -> Ranges {
        // (cost: the share of the range that goes, its softness included; which end)
        let cut = |r: &[f32; 4], v: (f32, f32)| -> (f32, bool) {
            let w = (r[1] - r[0]).max(1e-4);
            let (from_low, from_high) = ((v.1 + r[2] + 0.01 - r[0]).max(0.0) / w, (r[1] - v.0 + r[3] + 0.01).max(0.0) / w);
            if from_low <= from_high { (from_low, true) } else { (from_high, false) }
        };
        let apply = |r: &mut [f32; 4], v: (f32, f32), low: bool| {
            if low {
                r[0] = round4((v.1 + r[2] + 0.01).min(r[1]));
            } else {
                r[1] = round4((v.0 - r[3] - 0.01).max(r[0]));
            }
        };
        if self.mode == 1 {
            let v: Vec<(f32, f32)> = (0..3).map(|c| span(k.iter().map(|k| k.rgb[c]))).collect();
            let best = (0..3).min_by(|a, b| cut(&self.rgb[*a], v[*a]).0.total_cmp(&cut(&self.rgb[*b], v[*b]).0)).unwrap_or(0);
            let low = cut(&self.rgb[best], v[best]).1;
            apply(&mut self.rgb[best], v[best], low);
            return self;
        }
        let (sv, lv) = (span(k.iter().map(|k| k.s)), span(k.iter().map(|k| k.l)));
        let (sc, lc) = (cut(&self.sat, sv), cut(&self.lum, lv));
        let hue = if self.mode == 0 { hue_arc(k) } else { None }.map(|(c, w)| {
            let d = (c - self.hue[0] + 0.5).rem_euclid(1.0) - 0.5;
            let (lo, hi, hw) = (d - w * 0.5, d + w * 0.5, self.hue[1] * 0.5);
            let soft = self.hue[2];
            let (a, b) = ((hi + hw + soft).max(0.0) / self.hue[1].max(1e-4), (hw - lo + soft).max(0.0) / self.hue[1].max(1e-4));
            if a <= b { (a, true, lo, hi) } else { (b, false, lo, hi) }
        });
        let hc = hue.map_or(f32::MAX, |h| h.0);
        let sat_cost = if self.mode == 0 { sc.0 } else { f32::MAX };
        if hc <= sat_cost && hc <= lc.0 {
            if let Some((_, low, lo, hi)) = hue {
                let hw = self.hue[1] * 0.5;
                let (a, b) = if low { ((hi + self.hue[2]).min(hw), hw) } else { (-hw, (lo - self.hue[2]).max(-hw)) };
                self.hue[0] = round4((self.hue[0] + (a + b) * 0.5).rem_euclid(1.0));
                self.hue[1] = round4((b - a).clamp(0.0, 1.0));
            }
        } else if sat_cost <= lc.0 {
            apply(&mut self.sat, sv, sc.1);
        } else {
            apply(&mut self.lum, lv, lc.1);
        }
        self
    }
    /// The parameters of its mode.
    pub fn json(&self) -> Map<String, Value> {
        let v = |x: &[f32]| json!(x.iter().map(|f| num(*f)).collect::<Vec<_>>());
        let mut m = Map::new();
        match self.mode {
            0 => {
                m.insert("qual_hue".into(), v(&self.hue[..3]));
                m.insert("qual_sat".into(), v(&self.sat));
                m.insert("qual_lum".into(), v(&self.lum));
            }
            1 => {
                for (i, id) in ["qual_r", "qual_g", "qual_b"].into_iter().enumerate() {
                    m.insert(id.into(), v(&self.rgb[i]));
                }
            }
            _ => {
                m.insert("qual_lum".into(), v(&self.lum));
            }
        }
        m
    }
}

impl Ranges {
    pub fn of(v: impl Fn(&str) -> [f32; 4]) -> Ranges {
        Ranges { mode: v("qual_mode")[0] as usize, hue: v("qual_hue"), sat: v("qual_sat"), lum: v("qual_lum"), rgb: ["qual_r", "qual_g", "qual_b"].map(v) }
    }
    pub fn picked(self, how: Pick, k: &[KeyColor]) -> Ranges {
        match how {
            Pick::Replace => self.replace(k),
            Pick::Add => self.grown(k),
            Pick::Subtract => self.remove(k),
        }
    }
    /// How much of a colour is in the key (mirror of `qualify` in layer.metal, without what cleans and turns it).
    pub fn strength(&self, k: &KeyColor) -> f32 {
        let sm = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let band = |x: f32, r: [f32; 4]| {
            (if r[0] <= 0.0 { 1.0 } else { sm(r[0] - r[2] - 1e-5, r[0] + 1e-5, x) }) * (if r[1] >= 1.0 { 1.0 } else { 1.0 - sm(r[1] - 1e-5, r[1] + r[3] + 1e-5, x) })
        };
        match self.mode {
            0 => {
                let (d, hw) = (((k.h - self.hue[0] + 0.5).rem_euclid(1.0) - 0.5).abs(), self.hue[1] * 0.5);
                let all = hw >= 0.499;
                let hue = if all { 1.0 } else { (1.0 - sm(hw, hw + self.hue[2] + 1e-4, d)) * sm(0.0, 0.03, k.s) };
                hue * band(k.s, self.sat) * band(k.l, self.lum)
            }
            1 => (0..3).map(|c| band(k.rgb[c], self.rgb[c])).product(),
            _ => band(k.l, self.lum),
        }
    }
}

// ------------------------------------------------------------------ the volume
/// Colours that stand for a stroke: the farthest from each other, until none is farther from them than this, or there are so many.
const NEAR: f32 = 0.015;
const STROKE: usize = 24;
pub fn stroke(k: &[KeyColor]) -> Vec<[f32; 3]> {
    let dist = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt();
    let Some(first) = k.first() else { return vec![] };
    let round = |c: [f32; 3]| c.map(round4);
    let mut out = vec![round(first.rgb)];
    let mut far: Vec<f32> = k.iter().map(|x| dist(x.rgb, first.rgb)).collect();
    while out.len() < STROKE {
        let Some((i, d)) = far.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        if d < NEAR {
            break;
        }
        out.push(round(k[i].rgb));
        far.iter_mut().zip(k).for_each(|(f, x)| *f = f.min(dist(x.rgb, k[i].rgb)));
    }
    out
}
/// The key by volume (mirror of `volume_key` in layer.metal).
pub struct Volume {
    pub space: usize,
    pub size: f32,
    pub soft: f32,
    add: Vec<[f32; 3]>,
    sub: Vec<[f32; 3]>,
}
impl Volume {
    pub fn new(strokes: &[KeyStroke], v: impl Fn(&str) -> [f32; 4]) -> Volume {
        let space = v("qual_space")[0] as usize;
        let of = |sub: bool| strokes.iter().filter(|x| x.sub == sub).flat_map(|x| x.colors.iter().map(|c| pn_render::grade::key_axes(space, *c))).collect();
        Volume { space, size: v("qual_size")[0], soft: v("qual_soft")[0], add: of(false), sub: of(true) }
    }
    pub fn strength(&self, k: &KeyColor) -> f32 {
        let sm = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let x = pn_render::grade::key_axes(self.space, k.rgb);
        let near = |v: &[[f32; 3]]| v.iter().map(|p| (0..3).map(|i| (p[i] - x[i]).powi(2)).sum::<f32>()).fold(f32::MAX, f32::min).sqrt();
        if self.add.is_empty() {
            return 0.0;
        }
        let a = near(&self.add);
        let q = 1.0 - sm(self.size, self.size + self.soft + 1e-4, a);
        if self.sub.is_empty() {
            return q;
        }
        let w = 0.5 * self.soft + 1e-4;
        q * sm(-w, w, near(&self.sub) - a)
    }
}
// ------------------------------------------------------------------ the command
/// Places of one pick: a place, what lies between two corners, or a way.
fn places(a: &Args, src: &Source) -> Result<Vec<[f32; 2]>> {
    let one = |v: &Value, what: &str| -> Result<[f32; 2]> {
        let x: Vec<f64> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        ensure!(x.len() == 2, "{what}: a place in the frame is two numbers, [x, y], not {v}");
        ensure!(x.iter().all(|v| (0.0..=1.0).contains(v)), "{what}: {v} is outside of the frame: it goes from 0 to 1, from the top left");
        Ok([x[0] as f32, x[1] as f32])
    };
    if let Some(v) = a.get("xy") {
        return Ok(vec![one(v, "xy")?]);
    }
    if let Some(v) = a.get("points").and_then(Value::as_array) {
        ensure!(!v.is_empty(), "points: there is no place in it");
        // (a long way is not looked at more closely than this)
        let step = v.len().div_ceil(MOST);
        let last = v.len() - 1;
        return v.iter().enumerate().filter(|(i, _)| i % step == 0 || *i == last).map(|(_, v)| one(v, "points")).collect();
    }
    let v = a.get("patch").and_then(Value::as_array).filter(|v| v.len() == 4).context("pick needs xy (a place), patch (two corners, [x, y, x, y]) or points (a sweep)")?;
    let (p, q) = (one(&json!(v[..2]), "patch")?, one(&json!(v[2..]), "patch")?);
    let (lo, hi) = ([p[0].min(q[0]), p[1].min(q[1])], [p[0].max(q[0]), p[1].max(q[1])]);
    // every pixel of it, or as many as that
    let n = |c: usize, size: usize| (((hi[c] - lo[c]) * size as f32).ceil() as usize + 1).clamp(1, GRID);
    let (nx, ny) = (n(0, src.w), n(1, src.h));
    let at = |c: usize, i: usize, n: usize| lo[c] + (hi[c] - lo[c]) * (i as f32 + 0.5) / n as f32;
    Ok((0..ny).flat_map(|y| (0..nx).map(move |x| (x, y))).map(|(x, y)| [at(0, x, nx), at(1, y, ny)]).collect())
}
const MOST: usize = 1024;
const GRID: usize = 32;
/// Below this much of a picture a place is transparent.
const THERE: f32 = 0.5;
/// `grade(op=pick)`: the key of a node becomes, also holds, or no longer holds what is seen at places of the picture that reaches it.
pub fn pick(app: &App, a: &Args, seq: &SequenceRef, owner: Id, node: Option<Id>) -> Result<Out> {
    let asked = Pick::of(a.str("mode").unwrap_or("replace")).with_context(|| format!("mode is {}", Pick::IDS.join(", ")))?;
    let p = app.project();
    let clip = seq.clip(owner);
    let at = a.time("at", app, seq)?.unwrap_or_else(|| clip.map_or(seq.duration() / 2, |c| c.start + c.dur / 2));
    if let Some(c) = clip {
        if let Some((t, _, _)) = seq.find(owner).filter(|f| f.0.kind != TrackKind::Video) {
            bail!("clip:{owner} on {} is {}: there is no picture to pick from", seq.track_label(t.id), if t.kind == TrackKind::Audio { "sound" } else { "a subtitle" })
        }
        ensure!(at >= c.start && at < c.end(), "clip:{owner} is not there at that time: {} is outside of it ({} to {})", tc(seq, at), tc(seq, c.start), tc(seq, c.end()));
    }
    let graph = match clip {
        Some(c) => c.grade.clone(),
        None if owner == seq.id => seq.grade.clone(),
        None => p
            .groups
            .iter()
            .find(|g| g.id == owner)
            .and_then(|g| [&g.pre, &g.post].into_iter().flatten().find(|x| node.is_none_or(|n| x.node(n).is_some())).cloned()),
    };
    // the corrector that is set: the named one, else the first; a clip without a grade gets one
    let n = match (node, &graph) {
        (Some(n), Some(g)) => {
            let x = g.node(n).with_context(|| format!("no node:{owner}/{n}"))?;
            ensure!(x.kind == NodeType::Corrector, "node:{owner}/{n} is no corrector: it has no key");
            n
        }
        (Some(n), None) => bail!("no node:{owner}/{n}"),
        (None, Some(g)) => g.nodes.iter().find(|n| n.kind == NodeType::Corrector).map_or(0, |n| n.id),
        (None, None) => 0,
    };
    let mut targets = vec![(owner, n)];
    for t in a.strings("targets") {
        let params::Target::Node(o, m) = params::resolve(app, seq, &t)? else { bail!("'{t}' is not a node") };
        if !targets.contains(&(o, m)) {
            targets.push((o, m))
        }
    }
    let src = source(&app.engine, &p, seq, owner, n, at)?;
    let places = places(a, &src)?;
    let seen: Vec<[f32; 4]> = places.iter().map(|x| src.mean(x[0], x[1], 1)).collect();
    let clear = seen.iter().filter(|c| c[3] < THERE || !c.iter().all(|v| v.is_finite())).count();
    ensure!(clear == 0 || seen.len() > 1, "that place is transparent: there is no picture to pick from");
    ensure!(clear == 0, "{clear} of {} places are transparent: there is no picture to pick from", seen.len());
    let keys: Vec<KeyColor> = seen.iter().map(|c| src.key(*c)).collect();
    let s = schemas::node();
    let time = |o: Id, m: Id| params::key_time(&p, seq, &params::Target::Node(o, m), Some(at)).unwrap_or(at);
    let now = |id: &str| -> [f32; 4] {
        let d = s.find(id).map_or([0.0; 4], |i| s.defs[i].def);
        graph.as_ref().and_then(|g| g.node(n)).map_or(d, |x| x.params.value(s, id, time(owner, n)))
    };
    let base = Ranges::of(now);
    // the first pick of a node that has no key yet always replaces
    let had = now("qual_on")[0] > 0.5;
    let how = if had { asked } else { Pick::Replace };
    let next = base.picked(how, &keys);
    let volume = base.mode == 3;
    let mut values = if volume { Map::new() } else { next.json() };
    values.insert("qual_on".into(), json!(true));
    // a key by volume keeps the strokes
    let was: Vec<KeyStroke> = graph.as_ref().and_then(|g| g.node(n)).filter(|_| had).map(|x| x.strokes.clone()).unwrap_or_default();
    let drawn = |was: &[KeyStroke]| -> Vec<KeyStroke> {
        let s = KeyStroke { sub: how == Pick::Subtract, colors: stroke(&keys) };
        if how == Pick::Replace { vec![s] } else { was.iter().cloned().chain([s]).collect() }
    };
    let strokes = drawn(&was);
    ensure!(!volume || strokes.iter().any(|s| !s.sub), "there is nothing in the key to take this out of: a stroke that is in it comes first");
    let (va, vb) = (Volume::new(&was, now), Volume::new(&strokes, now));
    let old = |k: &KeyColor| if volume { va.strength(k) } else { base.strength(k) };
    let new = |k: &KeyColor| if volume { vb.strength(k) } else { next.strength(k) };
    let (_, info) = app.mutate(a, "Pick key", |p| {
        for (o, m) in &targets {
            let t = time(*o, *m);
            ed::mutate_graph(p, seq.id, *o, *m, |g| {
                let id = if *m == 0 { g.nodes.iter().find(|n| n.kind == NodeType::Corrector).context("no corrector node")?.id } else { *m };
                let x = g.node_mut(id).context("no such node")?;
                for (k, v) in &values {
                    x.params.set_json(s, k, v, Some(t))?
                }
                if volume {
                    x.strokes = strokes.clone();
                }
                Ok(())
            })?
        }
        Ok(())
    })?;
    let made = app.project();
    let id = match n {
        0 => made.seq(seq.id).and_then(|s| s.clip(owner)).and_then(|c| c.grade.as_ref()?.nodes.iter().find(|n| n.kind == NodeType::Corrector).map(|n| n.id)).unwrap_or(0),
        n => n,
    };
    let share = |f: &dyn Fn(&KeyColor) -> f32, list: &mut dyn Iterator<Item = KeyColor>| {
        let (mut on, mut all) = (0usize, 0usize);
        for k in list {
            on += (f(&k) > 0.5) as usize;
            all += 1;
        }
        (on as f64 / all.max(1) as f64 * 1e4).round() / 1e4
    };
    // a part of the pixels is enough to say how much of the picture it is
    let picture = || src.px.iter().step_by(7).filter(|c| c[3] >= THERE).map(|c| src.key(*c));
    let before = |x: &dyn Fn(&dyn Fn(&KeyColor) -> f32) -> f64| if had { x(&old) } else { 0.0 };
    let span = |f: &dyn Fn(&KeyColor) -> f32| {
        let v = span(keys.iter().map(f));
        [num(round4(v.0)), num(round4(v.1))]
    };
    let mut out = json!({
        "node": format!("node:{owner}/{id}"), "mode": how.id(), "qualifier": s.def("qual_mode").and_then(|d| d.choices.get(base.mode)),
        "picked": {"at": time_json(seq, at), "places": places.len(), "red": span(&|k| k.rgb[0]), "green": span(&|k| k.rgb[1]), "blue": span(&|k| k.rgb[2]), "saturation": span(&|k| k.s), "luma": span(&|k| k.l), "hue": hue_arc(&keys).map(|(c, w)| [num(round4((c - w * 0.5).rem_euclid(1.0))), num(round4((c + w * 0.5).rem_euclid(1.0)))])},
        "set": values,
        "picked_in_key": {"before": before(&|r| share(r, &mut keys.iter().copied())), "after": share(&new, &mut keys.iter().copied())},
    });
    // (a hand sees it, and waits for nothing)
    if pn_model::actor() != "person" {
        out["picture_in_key"] = json!({"before": before(&|r| share(r, &mut picture())), "after": share(&new, &mut picture())});
    }
    if had && !volume {
        out["was"] = json!(base.json());
    }
    if volume {
        out["strokes"] = json!({"in": strokes.iter().filter(|s| !s.sub).count(), "out": strokes.iter().filter(|s| s.sub).count(), "colors": strokes.iter().map(|s| s.colors.len()).sum::<usize>(), "was": was.len()});
    }
    if how != asked {
        out["note"] = json!(format!("the node had no key: the pick is its key, there was nothing to {} it {}", asked.id(), if asked == Pick::Add { "to" } else { "from" }));
    }
    if targets.len() > 1 {
        out["targets"] = json!(targets.iter().map(|(o, m)| format!("node:{o}/{m}")).collect::<Vec<_>>());
    }
    Ok(with(info, out).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(h: f32, s: f32, l: f32) -> KeyColor {
        KeyColor { rgb: [l; 3], h, s, l }
    }
    fn fresh() -> Ranges {
        let b = [0.0, 1.0, 0.05, 0.05];
        Ranges { mode: 0, hue: [0.5, 1.0, 0.05, 0.0], sat: b, lum: b, rgb: [b; 3] }
    }
    fn holds(r: &Ranges, k: &KeyColor) -> bool {
        let d = (k.h - r.hue[0] + 0.5).rem_euclid(1.0) - 0.5;
        d.abs() <= r.hue[1] * 0.5 + 1e-4 && (r.sat[0]..=r.sat[1]).contains(&k.s) && (r.lum[0]..=r.lum[1]).contains(&k.l)
    }
    #[test]
    fn picks_hold_what_was_swept() {
        // a sky around 0.58, and skin around red that wraps
        for set in [[(0.55, 0.4, 0.5), (0.60, 0.5, 0.6), (0.58, 0.45, 0.7)], [(0.97, 0.3, 0.5), (0.02, 0.4, 0.6), (0.05, 0.35, 0.4)]] {
            let k: Vec<KeyColor> = set.iter().map(|x| key(x.0, x.1, x.2)).collect();
            let r = fresh().replace(&k);
            assert!(k.iter().all(|k| holds(&r, k)), "{r:?}");
            assert!(r.hue[1] < 0.2, "the arc is the short one: {r:?}");
            assert!(!holds(&r, &key((set[0].0 + 0.4) % 1.0, 0.4, 0.5)));
        }
        // grey has no hue
        assert_eq!(fresh().replace(&[key(0.3, 0.0, 0.5)]).hue[1], 1.0);
    }
    #[test]
    fn adding_grows_and_removing_cuts() {
        let sky = [key(0.58, 0.5, 0.5), key(0.60, 0.55, 0.55)];
        let r = fresh().replace(&sky);
        let cyan = [key(0.50, 0.5, 0.5)];
        let g = r.grown(&cyan);
        assert!(holds(&g, &cyan[0]) && sky.iter().all(|k| holds(&g, k)), "{g:?}");
        assert!(g.hue[1] < 0.2);
        let c = g.remove(&cyan);
        assert!(!holds(&c, &cyan[0]), "{c:?}");
        assert!(holds(&c, &sky[1]), "what was not removed stays: {c:?}");
        // across red
        let red = fresh().replace(&[key(0.98, 0.5, 0.5)]);
        let both = red.grown(&[key(0.04, 0.5, 0.5)]);
        assert!(holds(&both, &key(0.98, 0.5, 0.5)) && holds(&both, &key(0.04, 0.5, 0.5)) && both.hue[1] < 0.2, "{both:?}");
        // a grey out of a white: by its lightness, which is what tells them apart; cut by saturation nothing would be left
        let white = fresh().replace(&[key(0.5, 0.0, 0.92)]);
        let c = white.grown(&[key(0.5, 0.0, 0.8)]).remove(&[key(0.5, 0.0, 0.8)]);
        assert!(holds(&c, &key(0.5, 0.0, 0.92)) && !holds(&c, &key(0.5, 0.0, 0.8)), "{c:?}");
        // luma mode cuts luma only
        let l = Ranges { mode: 2, ..fresh() }.remove(&[key(0.5, 0.5, 0.9)]);
        assert!(l.lum[1] < 0.9 && l.sat == fresh().sat);
        let m = Ranges { mode: 1, ..fresh() }.remove(&[key(0.5, 0.5, 0.95)]);
        assert!(m.rgb.iter().any(|c| c[1] < 0.95));
    }
}
