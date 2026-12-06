//! Curves of FBX: values at keys, how they go on between them (Bézier curves, whose handles are given or follow from the keys around), before the first and behind the
//! last. The format has no published description: what the numbers of a key mean is as ufbx reads it (Samuli Raivio, MIT).
use super::Track;

/// What lies beyond the keys.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Beyond {
    #[default]
    Stands,
    /// It goes on as it came.
    Straight,
    /// Again, so many times (None: always), as it is, the other way round each time, or from where it ended.
    Again(Option<u32>),
    Mirrored(Option<u32>),
    Onward(Option<u32>),
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum Go {
    Stands,
    /// At once the value of the next.
    Next,
    Straight,
    Bends,
}
#[derive(Copy, Clone, Debug, PartialEq)]
struct Key {
    t: f64,
    v: f64,
    go: Go,
    /// Handles: so far, and by so much.
    left: [f64; 2],
    right: [f64; 2],
}
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    keys: Vec<Key>,
    pub before: Beyond,
    pub behind: Beyond,
}
/// What is written of a key: flags, and four numbers of which the last two are bits.
pub type Written = (u32, [f32; 4]);

const CONSTANT: u32 = 0x2;
const CUBIC: u32 = 0x8;
const NEXT: u32 = 0x100;
const TCB: u32 = 0x200;
const USER: u32 = 0x400;
const CLAMP: u32 = 0x1000;
const FREE_OF_TIME: u32 = 0x2000;
const PROGRESSIVE: u32 = 0x4000;
const WEIGHT_RIGHT: u32 = 0x100_0000;
const WEIGHT_NEXT_LEFT: u32 = 0x200_0000;
const THIRD: f64 = 1.0 / 3.0;

/// The slope of a key by those around it.
fn by_itself(prev: Option<[f64; 2]>, at: [f64; 2], next: Option<[f64; 2]>, weights: [f64; 2], bias: f64, flags: u32) -> f64 {
    let slope = |a: [f64; 2], b: [f64; 2]| (b[1] - a[1]) / (b[0] - a[0]);
    let far = |w: f64| (w - 5.0).max(0.0).powi(2) * 40.0;
    let (p, n) = match (prev, next) {
        (Some(p), Some(n)) => (p, n),
        (Some(o), None) | (None, Some(o)) => {
            if flags & PROGRESSIVE != 0 || flags & CLAMP != 0 && o[1] == at[1] {
                return 0.0;
            }
            return slope(o, at) + if flags & FREE_OF_TIME == 0 { far(bias.abs() / 100.0).copysign(bias) } else { 0.0 };
        }
        _ => return 0.0,
    };
    if flags & CLAMP != 0 && (p[1] == at[1] || n[1] == at[1]) {
        return 0.0;
    }
    let mut s = slope(p, n);
    if flags & FREE_OF_TIME == 0 {
        let (l, r) = (slope(p, at), slope(at, n));
        let d = (at[0] - p[0]) / (n[0] - p[0]);
        s = s * 0.5 + (l * (1.0 - d) + r * d) * 0.5;
        let w = bias.abs() / 100.0;
        if w > 1e-4 {
            let to = if bias > 0.0 { r } else { l };
            let off = to - s;
            s = s * (1.0 - w) + to * w;
            s += far(w).copysign(if off.abs() > 1e-5 { off } else { bias })
        }
    }
    if flags & PROGRESSIVE != 0 {
        // no farther than the keys on either side
        let sign = if s >= 0.0 { 1.0 } else { -1.0 };
        let most = |w: f64, d: [f64; 2]| if w * d[0] > 0.0 { (sign * d[1] / (w * d[0])).max(0.0) } else { 0.0 };
        let (l, r) = (most(weights[0], [at[0] - p[0], at[1] - p[1]]), most(weights[1], [n[0] - at[0], n[1] - at[1]]));
        s = sign * (sign * s).min(l).min(r)
    }
    s
}
impl Curve {
    pub fn new(times: &[f64], values: &[f64], written: &[Written]) -> Option<Curve> {
        let n = times.len();
        if n == 0 || values.len() != n || !times.windows(2).all(|w| w[0] <= w[1]) || !times.iter().chain(values).all(|v| v.is_finite()) {
            return None;
        }
        let mut keys = Vec::with_capacity(n);
        // (the one before says how a key is come to)
        let (mut slope_left, mut weight_left) = (0.0, THIRD);
        for i in 0..n {
            let at = [times[i], values[i]];
            let (flags, data) = written.get(i).copied().unwrap_or((0x4, [0.0; 4]));
            let prev = (i > 0 && times[i - 1] < at[0]).then(|| [times[i - 1], values[i - 1]]);
            let next = (i + 1 < n && times[i + 1] > at[0]).then(|| [times[i + 1], values[i + 1]]);
            let sound = |v: f32| if v.is_finite() { v as f64 } else { 0.0 };
            let packed = data[2].to_bits();
            let weight = |on: u32, v: u32| if flags & on != 0 { (v as f64 * 1e-4).min(1.0) } else { THIRD };
            let (mut right, mut weight_right) = (sound(data[0]), weight(WEIGHT_RIGHT, packed & 0xffff));
            let (mut next_left, mut next_weight) = (sound(data[1]), weight(WEIGHT_NEXT_LEFT, packed >> 16));
            let straight = next.map_or(0.0, |n| (n[1] - at[1]) / (n[0] - at[0]));
            let go = if flags & CONSTANT != 0 {
                (right, next_left, weight_right, next_weight) = (0.0, 0.0, THIRD, THIRD);
                if flags & NEXT != 0 { Go::Next } else { Go::Stands }
            } else if flags & CUBIC != 0 {
                if flags & TCB != 0 {
                    // D. Kochanek, R. Bartels, Interpolating Splines with Local Tension, Continuity, and Bias Control, SIGGRAPH 1984
                    let (t, c, b) = (sound(data[0]), sound(data[1]), sound(f32::from_bits(packed)));
                    let l = prev.map_or(0.0, |p| (at[1] - p[1]) / (at[0] - p[0]));
                    let k = if prev.is_some() && next.is_some() { 0.5 } else { 1.0 } * (1.0 - t);
                    slope_left = k * ((1.0 + b) * (1.0 - c) * l + (1.0 - b) * (1.0 + c) * straight);
                    right = k * ((1.0 + b) * (1.0 + c) * l + (1.0 - b) * (1.0 - c) * straight);
                    (next_left, weight_right, next_weight) = (0.0, THIRD, THIRD)
                } else if flags & USER == 0 {
                    let w = [weight_left, weight_right];
                    let one = (slope_left + right).abs() <= 1e-4 || prev.is_none() || next.is_none();
                    let l = by_itself(prev, at, next, w, -slope_left, flags);
                    let r = by_itself(prev, at, next, w, right, flags);
                    // (of a key at an end there is one side)
                    (slope_left, right) = match (prev, next) {
                        (Some(_), None) => (l, l),
                        (None, Some(_)) => (r, r),
                        _ if one => (r, r),
                        _ => (l, r),
                    }
                }
                Go::Bends
            } else {
                (right, next_left, weight_right, next_weight) = (straight, straight, THIRD, THIRD);
                Go::Straight
            };
            let hand = |other: Option<[f64; 2]>, w: f64, s: f64| other.map_or([0.0; 2], |o| [w * (o[0] - at[0]).abs(), w * (o[0] - at[0]).abs() * s]);
            keys.push(Key { t: at[0], v: at[1], go, left: hand(prev, weight_left, slope_left), right: hand(next, weight_right, right) });
            (slope_left, weight_left) = (next_left, next_weight)
        }
        Some(Curve { keys, before: Beyond::Stands, behind: Beyond::Stands })
    }
    pub fn start(&self) -> f64 {
        self.keys[0].t
    }
    pub fn end(&self) -> f64 {
        self.keys[self.keys.len() - 1].t
    }
    /// It is another one at some moment than at another.
    pub fn moves(&self) -> bool {
        self.keys.iter().any(|k| k.v != self.keys[0].v || k.go == Go::Bends && (k.left[1] != 0.0 || k.right[1] != 0.0))
    }
    pub fn at(&self, t: f64) -> f64 {
        let (a, b) = (self.start(), self.end());
        if t < a {
            self.beyond(self.before, a - t, true)
        } else if t > b {
            self.beyond(self.behind, t - b, false)
        } else {
            self.among(t)
        }
    }
    fn beyond(&self, how: Beyond, by: f64, before: bool) -> f64 {
        let (first, last) = (&self.keys[0], &self.keys[self.keys.len() - 1]);
        let edge = if before { first } else { last };
        let long = last.t - first.t;
        let (most, mirrored, onward) = match how {
            Beyond::Stands => return edge.v,
            Beyond::Straight => {
                let h = if before { first.right } else { last.left };
                return if h[0] > 0.0 { edge.v + h[1] / h[0] * if before { -by } else { by } } else { edge.v };
            }
            Beyond::Again(n) => (n, false, false),
            Beyond::Mirrored(n) => (n, true, false),
            Beyond::Onward(n) => (n, false, true),
        };
        if most == Some(0) || !(long > 1e-9) {
            return edge.v;
        }
        let mut n = (by / long + 1e-12).floor();
        let mut rest = (by - n * long).max(0.0);
        if let Some(m) = most.map(f64::from).filter(|m| n >= *m) {
            (n, rest) = (m - 1.0, long)
        }
        if mirrored && n % 2.0 == 0.0 {
            rest = long - rest
        }
        if before {
            rest = long - rest
        }
        let v = self.among((first.t + rest).clamp(first.t, last.t));
        if onward { v + (last.v - first.v) * (n + 1.0) * if before { -1.0 } else { 1.0 } } else { v }
    }
    fn among(&self, t: f64) -> f64 {
        let i = self.keys.partition_point(|k| k.t <= t);
        if i == 0 {
            return self.keys[0].v;
        }
        let p = &self.keys[i - 1];
        let Some(q) = self.keys.get(i).filter(|_| p.t < t) else { return p.v };
        let d = q.t - p.t;
        let f = (t - p.t) / d;
        match p.go {
            Go::Stands => p.v,
            Go::Next => q.v,
            Go::Straight => p.v + (q.v - p.v) * f,
            Go::Bends => {
                let k = along(p.right[0] / d, 1.0 - q.left[0] / d, f);
                let u = 1.0 - k;
                u * u * u * p.v + 3.0 * u * k * (u * (p.v + p.right[1]) + k * (q.v - q.left[1])) + k * k * k * q.v
            }
        }
    }
}
/// Where on a Bézier curve from 0 to 1 with these two places between it is at `x`.
fn along(a: f64, b: f64, x: f64) -> f64 {
    if (a - THIRD).abs() < 1e-6 && (b - 2.0 * THIRD).abs() < 1e-6 {
        return x;
    }
    let at = |k: f64| {
        let u = 1.0 - k;
        3.0 * u * k * (u * a + k * b) + k * k * k
    };
    // (handles do not lead back: they are at most as long as the way)
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let m = 0.5 * (lo + hi);
        if at(m) < x { lo = m } else { hi = m }
    }
    0.5 * (lo + hi)
}
/// Curves of numbers that belong together; where there is none, one number.
#[derive(Clone, Debug, PartialEq)]
pub struct Curves(pub Vec<(Option<Curve>, f64)>);
impl Curves {
    pub fn at(&self, t: f64) -> Vec<f64> {
        self.0.iter().map(|(c, d)| c.as_ref().map_or(*d, |c| c.at(t))).collect()
    }
    pub fn end(&self) -> f64 {
        self.0.iter().filter_map(|c| c.0.as_ref()).map(Curve::end).fold(0.0, f64::max)
    }
    pub fn start(&self) -> f64 {
        self.0.iter().filter_map(|c| c.0.as_ref()).map(Curve::start).fold(f64::INFINITY, f64::min).min(1e9)
    }
    /// Something goes on beyond the last key.
    pub fn goes_on(&self) -> bool {
        self.0.iter().filter_map(|c| c.0.as_ref()).any(|c| c.behind != Beyond::Stands && c.moves())
    }
}
impl From<Curves> for Track {
    fn from(c: Curves) -> Track {
        let first = c.at(0.0);
        Track { times: vec![c.end()], wide: first.len(), values: first, curves: Some(std::sync::Arc::new(c)), ..Default::default() }
    }
}
/// A step as the file writes it beside its curves (the numbers of its curve node, `d|X` and the others), without them; what is not of curves as it is.
fn written(s: &super::Step) -> super::Step {
    use super::Step;
    let of = |t: &Track| t.curves.as_ref().map(|c| super::v3(&c.0.iter().map(|x| x.1).collect::<Vec<f64>>()));
    match s {
        Step::Moves(t) => of(t).map_or_else(|| s.clone(), Step::Move),
        Step::Scales(t) => of(t).map_or_else(|| s.clone(), Step::Scale),
        Step::Turns(t, o) => of(t).map_or_else(|| s.clone(), |v| Step::Turn(v, *o)),
        Step::Back(b) => Step::Back(Box::new(written(b))),
        _ => s.clone(),
    }
}
impl super::Asset {
    /// The scene as its file writes it, no time played: parts where the numbers beside their curves put them, shapes by the amounts written beside theirs,
    /// lenses as written (what ufbx's own tests hold an OBJ without a frame to: the scene as loaded).
    pub fn as_written(&self) -> super::Asset {
        let mut a = self.clone();
        for p in &mut a.parts {
            p.steps = p.steps.iter().map(written).collect();
            if let Some(s) = &mut p.scales {
                s.turn = s.turn.iter().map(written).collect();
                s.scale = written(&s.scale)
            }
            if let Some(c) = &mut p.camera {
                c.fovs = None
            }
            for b in &mut p.bodies {
                for x in &mut b.blends {
                    x.over = None
                }
            }
        }
        a
    }
}
