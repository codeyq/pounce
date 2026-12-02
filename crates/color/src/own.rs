//! Colour spaces of one's own (cm-custom-spaces): primaries, a white point and a curve of the families that the shaders have, or a curve that is found for a
//! pair of 1D LUTs. They are registered for the process; a place once taken is never reused, so a `ColorSpace` stays what it was.
use crate::{Category, ColorSpace, Gamut, Lut, SpaceDef, Transfer, TF_GAMMA, TF_LINEAR, TF_LOGLIN, TF_PIECEWISE, TfParams, Xy, rgb_to_xyz};
use pn_base::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A curve: code values <-> linear light.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// Pure power with odd extension.
    Gamma(f64),
    /// code = (1 + offset) * x^(1 / gamma) - offset above `cut` (linear light), slope * x below; odd.
    Piecewise { gamma: f64, offset: f64, slope: f64, cut: f64 },
    /// code = c * log2(a * x + b) + d above `cut` (linear light), e * x + f below.
    Log { a: f64, b: f64, c: f64, d: f64, e: f64, f: f64, cut: f64 },
}
impl Curve {
    pub fn decode(&self, v: f64) -> f64 {
        match *self {
            Curve::Linear => v,
            Curve::Gamma(g) => v.signum() * v.abs().powf(g),
            Curve::Piecewise { gamma, offset, slope, cut } => {
                let a = v.abs();
                v.signum() * if a <= slope * cut { a / slope } else { ((a + offset) / (1.0 + offset)).powf(gamma) }
            }
            Curve::Log { a, b, c, d, e, f, cut } => {
                if v > e * cut + f { (((v - d) / c).exp2() - b) / a } else { (v - f) / e }
            }
        }
    }
    pub fn encode(&self, x: f64) -> f64 {
        match *self {
            Curve::Linear => x,
            Curve::Gamma(g) => x.signum() * x.abs().powf(1.0 / g),
            Curve::Piecewise { gamma, offset, slope, cut } => {
                let a = x.abs();
                x.signum() * if a <= cut { slope * a } else { (1.0 + offset) * a.powf(1.0 / gamma) - offset }
            }
            Curve::Log { a, b, c, d, e, f, cut } => {
                if x > cut { c * (a * x + b).log2() + d } else { e * x + f }
            }
        }
    }
    pub fn params(&self) -> TfParams {
        let (kind, v): (u32, Vec<f64>) = match *self {
            Curve::Linear => (TF_LINEAR, vec![]),
            Curve::Gamma(g) => (TF_GAMMA, vec![g]),
            Curve::Piecewise { gamma, offset, slope, cut } => (TF_PIECEWISE, vec![gamma, 1.0 + offset, offset, slope, cut, slope * cut]),
            Curve::Log { a, b, c, d, e, f, cut } => (TF_LOGLIN, vec![a, b, c, d, e, f, cut, e * cut + f]),
        };
        let mut k = [0f32; 11];
        k.iter_mut().zip(v).for_each(|(o, x)| *o = x as f32);
        TfParams { kind, k }
    }
    /// Why it is no curve.
    fn check(&self) -> Result<()> {
        let all = self.numbers();
        ensure!(all.iter().all(|v| v.is_finite() && v.abs() < 1e6), "a number of the curve is not finite");
        match *self {
            Curve::Linear => {}
            Curve::Gamma(g) => ensure!((0.1..=10.0).contains(&g), "gamma {g} is out of range: 0.1 to 10"),
            Curve::Piecewise { gamma, offset, slope, cut } => {
                ensure!((0.1..=10.0).contains(&gamma), "gamma {gamma} is out of range: 0.1 to 10");
                ensure!((0.0..=1.0).contains(&offset), "offset {offset} is out of range: 0 to 1");
                ensure!(slope > 0.0 && cut >= 0.0 && cut < 1.0, "the line of the curve has a slope above 0 and ends at a cut of 0 to 1");
                let gap = (slope * cut - ((1.0 + offset) * cut.powf(1.0 / gamma) - offset)).abs();
                ensure!(gap < 2e-3, "the curve jumps at its cut by {gap:.4}: the line and the power do not meet at {cut}");
            }
            Curve::Log { a, b, c, d, e, f, cut } => {
                ensure!(a > 0.0 && c > 0.0 && e > 0.0, "a, c and e of the curve are above 0: it rises");
                ensure!(a * cut + b > 0.0, "there is no logarithm at the cut: a * cut + b is {}", a * cut + b);
                let gap = (e * cut + f - (c * (a * cut + b).log2() + d)).abs();
                ensure!(gap < 2e-3, "the curve jumps at its cut by {gap:.4}: the line and the logarithm do not meet at {cut}");
            }
        }
        // it rises, and goes back to where it came from
        let top = self.decode(1.0);
        ensure!(top.is_finite() && top > 1e-3 && top < 1e6, "the curve has {top} at code 1");
        let mut last = f64::NEG_INFINITY;
        for i in 0..=512 {
            let v = i as f64 / 512.0;
            let x = self.decode(v);
            ensure!(x.is_finite() && x >= last, "the curve does not rise at code {v:.3}");
            let back = self.encode(x);
            ensure!((back - v).abs() < 3e-3, "the curve does not go back to where it came from: code {v:.3} becomes {back:.3}");
            last = x;
        }
        Ok(())
    }
    fn numbers(&self) -> Vec<f64> {
        match *self {
            Curve::Linear => vec![],
            Curve::Gamma(g) => vec![g],
            Curve::Piecewise { gamma, offset, slope, cut } => vec![gamma, offset, slope, cut],
            Curve::Log { a, b, c, d, e, f, cut } => vec![a, b, c, d, e, f, cut],
        }
    }
    fn is_log(&self) -> bool {
        matches!(self, Curve::Log { .. })
    }
}
/// A space of one's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub id: String,
    pub name: String,
    pub primaries: [Xy; 3],
    pub white: Xy,
    pub curve: Curve,
    /// It describes the light of a scene, which is rendered for a display.
    pub scene: bool,
    pub cat: Category,
    /// Scene light of a neutral at which cameras that record it clip (`Transfer::sensor_clip`); None: that of the curve that is the same, if there is one.
    pub clip: Option<f64>,
}
struct Entry {
    own: Own,
    def: SpaceDef,
    clip: Option<f64>,
    /// Of what it is made of, the same in every process.
    stamp: u64,
}
/// Places, taken in order.
const MOST: usize = 256;
static PLACES: [OnceLock<Entry>; MOST] = [const { OnceLock::new() }; MOST];
/// How many are taken.
static COUNT: AtomicUsize = AtomicUsize::new(0);
static TAKING: Mutex<()> = Mutex::new(());
thread_local! {
    /// What is meant by a name without a mark on this thread: the spaces of the project that is worked on, then those of the library (`here`).
    static HERE: RefCell<Option<Arc<[String]>>> = const { RefCell::new(None) };
}
/// Between the name that people use and the mark of what it is made of. A project names a space with its mark: one name is one definition, whatever other
/// projects or the library call so.
pub const MARK: char = '@';
/// The name without the mark.
pub fn plain(id: &str) -> &str {
    id.split(MARK).next().unwrap_or(id)
}
fn taken() -> impl Iterator<Item = (u16, &'static Entry)> {
    PLACES.iter().take(COUNT.load(Ordering::Acquire)).enumerate().filter_map(|(i, p)| Some((i as u16, p.get()?)))
}
fn at(i: u16) -> &'static Own {
    &PLACES[i as usize].get().expect("a place that is taken").own
}
pub(crate) fn primaries(i: u16) -> (Xy, Xy, Xy, Xy) {
    let o = at(i);
    (o.primaries[0], o.primaries[1], o.primaries[2], o.white)
}
pub(crate) fn curve(i: u16) -> &'static Curve {
    &at(i).curve
}
pub(crate) fn scene(i: u16) -> bool {
    at(i).scene
}
pub(crate) fn clip(i: u16) -> Option<f64> {
    PLACES[i as usize].get().and_then(|e| e.clip)
}
/// The curve that Pounce has and that is this one.
fn same_curve(c: &Curve) -> Option<Transfer> {
    let is = |t: Transfer| (0..=64).map(|i| i as f64 / 64.0).all(|v| (t.decode(v) - c.decode(v)).abs() <= 1e-3 * c.decode(v).abs() + 1e-5);
    crate::SPACES.iter().map(|d| d.space.tf).find(|t| is(*t))
}
pub(crate) fn log(i: u16) -> bool {
    at(i).scene && at(i).curve.is_log()
}
fn entry(id: &str) -> Option<&'static Entry> {
    let of = |full: &str| taken().map(|x| x.1).find(|e| e.def.id == full);
    if id.contains(MARK) {
        return of(id);
    }
    let here = HERE.with_borrow(|h| h.clone());
    match here {
        Some(h) => h.iter().find(|f| plain(f) == id).and_then(|f| of(f)),
        // nothing is said of what is meant: the one that came last
        None => taken().map(|x| x.1).filter(|e| e.own.id == id).last(),
    }
}
pub(crate) fn find(id: &str) -> Option<&'static SpaceDef> {
    if COUNT.load(Ordering::Acquire) == 0 {
        return None;
    }
    entry(id).map(|e| &e.def)
}
/// What is meant on this thread until the guard goes: names with their marks, in order; the first of a name is the one that is meant without a mark.
pub fn here(names: Arc<[String]>) -> Here {
    Here(HERE.replace(Some(names)))
}
/// The same for as long as nothing else is said (the window, at every pass).
pub fn stay(names: Arc<[String]>) {
    HERE.set(Some(names))
}
pub struct Here(Option<Arc<[String]>>);
impl Drop for Here {
    fn drop(&mut self) {
        HERE.set(self.0.take())
    }
}
/// The spaces of one's own that are meant here, each name once.
pub fn own_spaces() -> Vec<&'static SpaceDef> {
    let all: Vec<&'static Entry> = match HERE.with_borrow(|h| h.clone()) {
        Some(h) => h.iter().filter_map(|f| entry(f)).collect(),
        None => {
            let mut v: Vec<&'static Entry> = taken().map(|x| x.1).collect();
            v.reverse();
            v
        }
    };
    let mut seen = std::collections::BTreeSet::new();
    all.into_iter().filter(|e| seen.insert(e.own.id.clone())).map(|e| &e.def).collect()
}
/// What a space was made of.
pub fn own_space(id: &str) -> Option<&'static Own> {
    entry(id.trim()).map(|e| &e.own)
}
/// Any of one's own is known in this process.
pub fn any() -> bool {
    COUNT.load(Ordering::Acquire) > 0
}
impl Own {
    /// Why it is no colour space.
    pub fn check(&self) -> Result<()> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        ensure!((2..=40).contains(&self.id.len()) && self.id.chars().all(plain) && self.id.starts_with(|c: char| c.is_ascii_lowercase()), "'{}' is no id: 2 to 40 small letters, digits and dashes, a letter first", self.id);
        ensure!(!["auto", "native", "unknown", "none", "inherit"].contains(&&*self.id), "'{}' means something else", self.id);
        ensure!(crate::space::delivered(&self.id).is_none(), "'{}' is a space that Pounce has", self.id);
        ensure!((1..=80).contains(&self.name.trim().chars().count()), "a space has a name of up to 80 characters");
        let [r, g, b] = self.primaries;
        let w = self.white;
        for (n, p) in [("red", r), ("green", g), ("blue", b), ("white", w)] {
            ensure!(p.0.is_finite() && p.1.is_finite() && p.0.abs() <= 2.0 && p.1.abs() <= 2.0, "the chromaticity of {n} is none: x {} y {}", p.0, p.1);
            ensure!(p.1.abs() > 1e-6, "the chromaticity of {n} has y 0: it is no light");
        }
        ensure!(w.1 > 0.05 && w.0 > 0.0 && w.0 + w.1 < 1.0, "the white point ({}, {}) is no white", w.0, w.1);
        let cross = |a: Xy, b: Xy, c: Xy| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let whole = cross(r, g, b);
        ensure!(whole.abs() > 0.01, "the three primaries lie on a line");
        let (wr, wg, wb) = (cross(w, g, b) / whole, cross(r, w, b) / whole, cross(r, g, w) / whole);
        ensure!(wr > 0.0 && wg > 0.0 && wb > 0.0, "the white point ({}, {}) is not inside of the triangle of the primaries", w.0, w.1);
        let m = rgb_to_xyz(r, g, b, w);
        let one = m.apply([1.0; 3]);
        ensure!(m.0.iter().all(|v| v.is_finite()) && (one[1] - 1.0).abs() < 1e-6, "these primaries and this white make no space");
        ensure!(self.clip.is_none_or(|c| c.is_finite() && (0.18..=1000.0).contains(&c)), "cameras clip at a scene light of 0.18 to 1000 (clip)");
        self.curve.check()
    }
    fn stamp(&self) -> u64 {
        let p = self.curve.params();
        let mut v: Vec<f64> = self.primaries.iter().chain([&self.white]).flat_map(|p| [p.0, p.1]).collect();
        v.extend(self.curve.numbers());
        v.extend([p.kind as f64, self.scene as u8 as f64, self.cat as u8 as f64, self.clip.unwrap_or(-1.0)]);
        hash64(bytemuck::cast_slice(&v), 0x0_5bace)
    }
    /// The name with the mark of what it is made of.
    pub fn marked(&self) -> String {
        format!("{}{MARK}{:012x}", self.id, self.stamp() & 0xffff_ffff_ffff)
    }
    fn def(&self, i: u16) -> SpaceDef {
        let text = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
        SpaceDef { id: text(&self.marked()), name: text(self.name.trim()), space: ColorSpace { gamut: Gamut::Own(i), tf: Transfer::Own(i) }, cat: self.cat, vendor: "" }
    }
    /// Known from now on, by its name with its mark; the same again is the same.
    pub fn known(&self) -> Result<&'static SpaceDef> {
        self.check()?;
        let _one = TAKING.lock().unwrap_or_else(|e| e.into_inner());
        let marked = self.marked();
        if let Some((_, e)) = taken().find(|(_, e)| e.def.id == marked) {
            return Ok(&e.def);
        }
        let i = COUNT.load(Ordering::Acquire);
        ensure!(i < MOST, "more than {MOST} colour spaces of one's own were seen since Pounce was started: start it again");
        let clip = self.clip.or_else(|| same_curve(&self.curve).filter(|t| self.scene && t.scene_referred()).and_then(|t| t.sensor_clip()));
        let e = PLACES[i].get_or_init(|| Entry { own: self.clone(), def: self.def(i as u16), clip, stamp: self.stamp() });
        COUNT.store(i + 1, Ordering::Release);
        Ok(&e.def)
    }
}
/// What a space is, as a number: other primaries or another curve are another one. None: there is none of that name.
pub fn stamp_of(id: &str) -> Option<u64> {
    if COUNT.load(Ordering::Acquire) == 0 {
        return None;
    }
    entry(&id.trim().to_ascii_lowercase()).map(|e| e.stamp)
}
/// The same by its place.
pub(crate) fn stamp_at(i: u16) -> u64 {
    PLACES[i as usize].get().map_or(0, |e| e.stamp)
}

// ------------------------------------------------------------------ a curve for a pair of LUTs
/// The curve that a pair of 1D LUTs describes (code to linear light and back), and how far in code values it is from the first of them at most.
pub fn curve_of_luts(to: &Lut, from: &Lut) -> Result<(Curve, f64)> {
    for (l, n) in [(to, "to_linear"), (from, "from_linear")] {
        ensure!(!l.is_3d() && l.shaper.len() >= 16, "the LUT {n} is no curve: a 1D LUT with 16 entries or more");
        ensure!(l.shaper.iter().all(|r| r.iter().all(|v| v.is_finite()) && (r[0] - r[1]).abs() <= 1e-3 * r[0].abs().max(0.05) && (r[0] - r[2]).abs() <= 1e-3 * r[0].abs().max(0.05)), "the LUT {n} is no curve: its three channels differ");
    }
    const N: usize = 256;
    let look = |l: &Lut, v: f64| l.sample([v as f32; 3])[0] as f64;
    let pts: Vec<(f64, f64)> = (0..=N).map(|i| i as f64 / N as f64).map(|v| (look(to, v), v)).collect();
    ensure!(pts.windows(2).all(|w| w[1].0 > w[0].0), "to_linear does not rise");
    let mut best: Option<(Curve, f64)> = None;
    let mut see = |c: Curve| {
        let far = pts.iter().map(|(x, v)| (c.encode(*x) - v).abs()).fold(0.0, |a: f64, b| if b.is_nan() { f64::INFINITY } else { a.max(b) });
        if best.as_ref().is_none_or(|b| far < b.1 - 1e-9) {
            best = Some((c, far))
        }
    };
    see(Curve::Linear);
    // a power: the slope of the logarithms
    let logs: Vec<(f64, f64)> = pts.iter().filter(|p| p.0 > 1e-6 && p.1 > 1e-6).map(|p| (p.0.ln(), p.1.ln())).collect();
    let (sx, sy) = logs.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 * p.0, s.1 + p.0 * p.1));
    if sy > 1e-9 {
        see(Curve::Gamma(sx / sy));
    }
    for j in (0..N / 2).step_by(2) {
        let (low, high) = (&pts[..=j], &pts[j..]);
        // a line and a power
        if let Some((gamma, offset, slope)) = power_above(low, high) {
            if let Some(cut) = meet(pts[j.saturating_sub(4)].0.max(0.0), pts[j + 4].0, &|x| slope * x - ((1.0 + offset) * x.max(0.0).powf(1.0 / gamma) - offset)) {
                see(Curve::Piecewise { gamma, offset, slope, cut });
            }
        }
        // a line and a logarithm
        if let Some((b, c, d)) = log_above(high) {
            let (e, f) = if j < 3 { tangent(b, c, d, pts[j].0) } else { line(low) };
            let cut = if j < 3 { Some(pts[j].0) } else { meet(pts[j.saturating_sub(4)].0, pts[j + 4].0, &|x| e * x + f - (c * (x + b).max(1e-12).log2() + d)) };
            if let Some(cut) = cut.filter(|x| x + b > 0.0) {
                see(Curve::Log { a: 1.0, b, c, d, e, f, cut });
            }
        }
    }
    let (c, far) = best.context("no curve")?;
    ensure!(far <= 1e-3, "the curve of to_linear is none that Pounce can compute (a power, a line and a power, a line and a logarithm): the nearest one is {far:.4} away");
    c.check()?;
    let (a, b) = (from.shaper_min[0] as f64, from.shaper_max[0] as f64);
    let n = from.shaper.len();
    for (i, r) in from.shaper.iter().enumerate() {
        let (x, v) = (a + (b - a) * i as f64 / (n - 1) as f64, r[0] as f64);
        if (0.0..=1.0).contains(&v) && x >= pts[0].0 && x <= pts[N].0 {
            let back = c.decode(v);
            ensure!((back - x).abs() <= 0.02 * x.abs() + 0.004, "the two LUTs do not go back and forth: light {x:.4} becomes code {v:.4}, which is light {back:.4}");
        }
    }
    Ok((c, far))
}
/// Straight line through points: (slope, value at 0).
fn line(p: &[(f64, f64)]) -> (f64, f64) {
    let n = p.len() as f64;
    let (mx, my) = (p.iter().map(|p| p.0).sum::<f64>() / n, p.iter().map(|p| p.1).sum::<f64>() / n);
    let (sxx, sxy) = p.iter().fold((0.0, 0.0), |s, p| (s.0 + (p.0 - mx) * (p.0 - mx), s.1 + (p.0 - mx) * (p.1 - my)));
    let e = if sxx > 0.0 { sxy / sxx } else { 1.0 };
    (e, my - e * mx)
}
fn tangent(b: f64, c: f64, d: f64, x: f64) -> (f64, f64) {
    let e = c / ((x + b).max(1e-12) * std::f64::consts::LN_2);
    (e, c * (x + b).max(1e-12).log2() + d - e * x)
}
/// Where a function changes its sign, else where it is nearest to 0.
fn meet(a: f64, b: f64, f: &dyn Fn(f64) -> f64) -> Option<f64> {
    let at = |i: usize| a + (b - a) * i as f64 / 64.0;
    for i in 0..64 {
        let (mut x, mut y) = (at(i), at(i + 1));
        if f(x) * f(y) <= 0.0 {
            for _ in 0..60 {
                let m = (x + y) / 2.0;
                if f(x) * f(m) <= 0.0 { y = m } else { x = m }
            }
            return Some((x + y) / 2.0);
        }
    }
    (0..=64).map(at).min_by(|x, y| f(*x).abs().total_cmp(&f(*y).abs()))
}
/// The least of a function of one number between two, where it has one valley.
fn least(mut a: f64, mut b: f64, f: &dyn Fn(f64) -> f64) -> f64 {
    let g = 0.618_033_988_749_894_9;
    let (mut c, mut d) = (b - g * (b - a), a + g * (b - a));
    for _ in 0..60 {
        if f(c) < f(d) {
            b = d;
        } else {
            a = c;
        }
        c = b - g * (b - a);
        d = a + g * (b - a);
    }
    (a + b) / 2.0
}
/// v = c * log2(x + b) + d
fn log_above(p: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    let floor = p.first()?.0;
    let fit = |b: f64| -> Option<(f64, f64, f64)> {
        let q: Vec<(f64, f64)> = p.iter().filter(|p| p.0 + b > 1e-12).map(|p| ((p.0 + b).log2(), p.1)).collect();
        if q.len() < p.len() {
            return None;
        }
        let (c, d) = line(&q);
        Some((c, d, q.iter().map(|q| (c * q.0 + d - q.1).powi(2)).sum::<f64>()))
    };
    // b from just above -floor on, on a scale of logarithms
    let of = |t: f64| t.exp() - floor;
    let t = least((1e-7f64).ln(), (2.0f64).ln(), &|t| fit(of(t)).map_or(f64::INFINITY, |x| x.2));
    let b = of(t);
    let (c, d, _) = fit(b)?;
    (c > 0.0).then_some((b, c, d))
}
/// v = (1 + offset) * x^(1 / gamma) - offset above, slope * x below.
fn power_above(low: &[(f64, f64)], high: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    let fit = |o: f64| -> (f64, f64) {
        let q = high.iter().filter(|p| p.0 > 1e-9).map(|p| (p.0.ln(), ((p.1 + o) / (1.0 + o)).max(1e-9).ln()));
        let (sx, sy) = q.clone().fold((0.0, 0.0), |s, p| (s.0 + p.0 * p.0, s.1 + p.0 * p.1));
        let k = if sx > 0.0 { sy / sx } else { 1.0 };
        (1.0 / k.max(1e-6), q.map(|p| (k * p.0 - p.1).powi(2)).sum())
    };
    let o = least(0.0, 0.5, &|o| fit(o).1);
    let gamma = fit(o).0;
    let (sx, sy) = low.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 * p.0, s.1 + p.0 * p.1));
    (sx > 0.0 && sy > 0.0).then(|| (gamma, o, sy / sx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find_space, space, spaces};
    pub(crate) fn slog3() -> Curve {
        let k = std::f64::consts::LOG2_10;
        Curve::Log { a: 1.0 / 0.19, b: 0.01 / 0.19, c: 261.5 / 1023.0 / k, d: 420.0 / 1023.0, e: (171.2102946929 - 95.0) / 0.01125 / 1023.0, f: 95.0 / 1023.0, cut: 0.01125 }
    }
    const SRGB: Curve = Curve::Piecewise { gamma: 2.4, offset: 0.055, slope: 12.92, cut: 0.0031308 };
    fn own(id: &str, curve: Curve) -> Own {
        Own { id: id.into(), name: id.to_uppercase(), primaries: [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)], white: (0.3127, 0.3290), curve, scene: curve.is_log(), cat: if curve.is_log() { Category::Camera } else { Category::Display }, clip: None }
    }
    /// Registered sRGB and S-Log3 are the built-in ones: forth, back, by their shader constants, and through a conversion.
    #[test]
    fn registered_spaces_equal_the_built_in_ones() {
        let s = own("t-srgb", SRGB).known().unwrap();
        let l = Own { primaries: [(0.766, 0.275), (0.225, 0.800), (0.089, -0.087)], ..own("t-slog3", slog3()) }.known().unwrap();
        for (a, b) in [(s.space, space("srgb")), (l.space, space("slog3-sgamut3cine"))] {
            for i in -40..=1100 {
                let v = i as f64 / 1000.0;
                assert!((a.tf.decode(v) - b.tf.decode(v)).abs() <= 1e-9 * b.tf.decode(v).abs().max(1.0), "{v}");
                let x = b.tf.decode(v);
                assert!((a.tf.encode(x) - b.tf.encode(x)).abs() < 1e-7, "{x}");
            }
            assert_eq!(a.tf.params().kind, b.tf.params().kind);
            for (p, q) in a.tf.params().k.iter().zip(b.tf.params().k) {
                assert!((p - q).abs() <= 1e-5 * q.abs().max(1.0), "{:?} {:?}", a.tf.params(), b.tf.params());
            }
            assert_eq!((a.scene_referred(), a.tf.is_log(), a.tf.sensor_clip()), (b.scene_referred(), b.tf.is_log(), b.tf.sensor_clip()));
            for (p, q) in a.gamut.to_xyz().0.iter().zip(b.gamut.to_xyz().0) {
                assert!((p - q).abs() < 1e-12);
            }
            let (x, y) = (a.convert(space("acescct"), [0.2, 0.5, 0.7]), b.convert(space("acescct"), [0.2, 0.5, 0.7]));
            assert!(x.iter().zip(y).all(|(x, y)| (x - y).abs() < 1e-9));
        }
        assert_eq!(find_space("T-SRGB").unwrap().id, own("t-srgb", SRGB).marked());
        assert!(spaces().iter().any(|d| plain(d.id) == "t-slog3") && spaces().iter().any(|d| d.id == "srgb"));
        assert!(own("t-srgb", SRGB).known().unwrap().space == s.space, "the same again is the same");
        // one name, two definitions: each by its mark; the name alone is what is meant here
        let other = own("t-srgb", Curve::Gamma(2.2)).known().unwrap();
        assert!(other.space != s.space && other.id != s.id && find_space(s.id).unwrap().space == s.space && find_space(other.id).unwrap().space == other.space);
        for (first, second) in [(s, other), (other, s)] {
            let _here = here(Arc::from([first.id.to_string(), second.id.to_string(), "t-none@000000000000".into()]));
            assert!(find_space("t-srgb").unwrap().id == first.id && find_space("t-slog3").is_none(), "what is not meant here has no name here");
            assert!(find_space(l.id).is_some(), "with its mark it is known");
            assert_eq!(own_spaces().iter().map(|d| d.id).collect::<Vec<_>>(), [first.id]);
            let _nothing = here(Arc::from([]));
            assert!(find_space("t-srgb").is_none() && own_spaces().is_empty());
        }
        assert!((s.space.tf.decode(0.5) - space("srgb").tf.decode(0.5)).abs() < 1e-9, "what was there stays what it was");
        std::thread::spawn(|| assert!(find_space("t-srgb").is_some())).join().unwrap();
        // the mark is of what it is made of, not of what it is called
        assert_eq!(Own { name: "Other".into(), ..own("t-srgb", SRGB) }.marked(), s.id);
        for o in [Own { clip: Some(5.0), ..own("t-srgb", SRGB) }, Own { white: (0.3128, 0.3290), ..own("t-srgb", SRGB) }, Own { scene: true, ..own("t-srgb", SRGB) }, Own { cat: Category::Working, ..own("t-srgb", SRGB) }, own("t-srgb", Curve::Gamma(2.2 + 1e-12))] {
            assert!(o.marked() != s.id && o.marked() != other.id, "{o:?}");
        }
    }
    #[test]
    fn what_is_no_space_is_refused() {
        let bad = |f: &dyn Fn(&mut Own), why: &str| {
            let mut o = own("t-bad", SRGB);
            f(&mut o);
            let e = o.known().err().unwrap_or_else(|| panic!("{why}: taken")).to_string();
            assert!(e.contains(why), "{why}: {e}");
            assert!(find_space("t-bad").is_none());
        };
        own("t-good", SRGB).check().unwrap();
        bad(&|o| o.id = "srgb".into(), "that Pounce has");
        bad(&|o| o.id = "s-log3".into(), "that Pounce has");
        for id in ["", "x", "With Space", "Big", "auto", "1st", "a/b", "ü"] {
            assert!(Own { id: id.into(), ..own("t-x", SRGB) }.check().is_err(), "{id}");
        }
        bad(&|o| o.name = "  ".into(), "name");
        bad(&|o| o.primaries[1] = (0.395, 0.195), "on a line");
        bad(&|o| o.primaries[0] = (f64::NAN, 0.3), "the chromaticity of red is none");
        bad(&|o| o.primaries[2] = (0.15, 0.0), "y 0");
        bad(&|o| o.primaries[2] = (3.0, 0.1), "the chromaticity of blue is none");
        bad(&|o| o.white = (0.7, 0.2), "not inside of the triangle");
        bad(&|o| o.white = (0.0, 0.0), "y 0");
        bad(&|o| o.white = (0.5, 0.6), "no white");
        bad(&|o| o.clip = Some(f64::NAN), "clip");
        bad(&|o| o.clip = Some(0.0), "clip");
        bad(&|o| o.curve = Curve::Gamma(0.0), "gamma");
        bad(&|o| o.curve = Curve::Gamma(f64::INFINITY), "not finite");
        bad(&|o| o.curve = Curve::Piecewise { gamma: 2.4, offset: 0.055, slope: 6.0, cut: 0.0031308 }, "jumps");
        bad(&|o| o.curve = Curve::Piecewise { gamma: 2.4, offset: 0.055, slope: -1.0, cut: 0.0 }, "slope");
        bad(&|o| o.curve = Curve::Piecewise { gamma: 2.4, offset: 2.0, slope: 12.92, cut: 0.0031308 }, "offset");
        let Curve::Log { a, b, c, d, e, f, cut } = slog3() else { panic!() };
        bad(&|o| o.curve = Curve::Log { a, b, c: -c, d, e, f, cut }, "above 0");
        bad(&|o| o.curve = Curve::Log { a, b, c, d, e: e * 2.0, f, cut }, "jumps");
        bad(&|o| o.curve = Curve::Log { a, b: -1.0, c, d, e, f, cut }, "no logarithm");
        bad(&|o| o.curve = Curve::Log { a, b, c, d: d + 0.1, e, f, cut }, "jumps");
        bad(&|o| o.curve = Curve::Log { a: 1.0, b: 0.0, c: 0.01, d: 0.1, e: 2.0, f: 0.0, cut: 1.0 }, "jumps");
    }
    fn pair(c: &Curve, n: usize, top: f64) -> (Lut, Lut) {
        let one = |f: &dyn Fn(f64) -> f64, max: f64| Lut { shaper: (0..n).map(|i| [f(i as f64 / (n - 1) as f64 * max) as f32; 3]).collect(), shaper_min: [0.0; 3], shaper_max: [max as f32; 3], ..Default::default() };
        (one(&|v| c.decode(v), 1.0), one(&|x| c.encode(x), top))
    }
    /// A pair of LUTs: the curve that made them is found, whichever of the families it is of.
    #[test]
    fn the_curve_of_a_pair_of_luts_is_found() {
        let clog = Curve::Log { a: 10.0, b: 1.0, c: 0.12, d: 0.1, e: 0.12 * 10.0 / std::f64::consts::LN_2, f: 0.1, cut: 0.0 };
        for (c, top) in [(SRGB, 1.0), (slog3(), slog3().decode(1.0)), (Curve::Gamma(2.2), 1.0), (Curve::Gamma(2.6), 1.0), (Curve::Linear, 1.0), (clog, clog.decode(1.0))] {
            c.check().unwrap();
            let (to, from) = pair(&c, 4096, top);
            let (got, far) = curve_of_luts(&to, &from).unwrap_or_else(|e| panic!("{c:?}: {e:#}"));
            assert!(far <= 1e-3, "{c:?} {got:?} {far}");
            for i in 0..=100 {
                let v = i as f64 / 100.0;
                assert!((got.encode(c.decode(v)) - v).abs() <= 1.2e-3, "{c:?} {got:?} at {v}: {}", got.encode(c.decode(v)));
            }
        }
        let (to, from) = pair(&SRGB, 1024, 1.0);
        let (other, back) = pair(&Curve::Gamma(1.2), 1024, 1.0);
        assert!(curve_of_luts(&to, &back).unwrap_err().to_string().contains("back and forth"));
        assert!(curve_of_luts(&other, &from).unwrap_err().to_string().contains("back and forth"));
        assert!(curve_of_luts(&Lut::identity(5), &from).unwrap_err().to_string().contains("to_linear is no curve"));
        assert!(curve_of_luts(&to, &Lut::identity(5)).unwrap_err().to_string().contains("from_linear is no curve"));
        let mut tinted = to.clone();
        tinted.shaper[500][1] += 0.05;
        assert!(curve_of_luts(&tinted, &from).unwrap_err().to_string().contains("channels differ"));
        let mut falls = to.clone();
        falls.shaper.reverse();
        assert!(curve_of_luts(&falls, &from).unwrap_err().to_string().contains("does not rise"));
        // a curve of no family: a staircase
        let stairs = Lut { shaper: (0..1024).map(|i| [((i / 128) as f32 + (i % 128) as f32 * 0.01 / 128.0) / 8.0; 3]).collect(), ..to.clone() };
        assert!(curve_of_luts(&stairs, &from).unwrap_err().to_string().contains("none that Pounce can compute"));
    }
}
