//! Properties over time (format 1.0, Properties): still or keyframes with easing handles per axis, positions along their curves, outlines.
use super::paths::{Node, Path};
use super::{num, number};
use serde_json::Value;

/// Keyframes of one property.
const MOST: usize = 100_000;
#[derive(Clone, Debug)]
pub struct Prop {
    keys: Vec<Key>,
    still: Vec<f64>,
}
#[derive(Clone, Debug)]
struct Key {
    t: f64,
    s: Vec<f64>,
    /// Old files: the value at the end of the stretch.
    e: Option<Vec<f64>>,
    hold: bool,
    ease: Ease,
    /// Tangents of a path, out of this one and into the next one.
    to: Option<[f64; 2]>,
    ti: Option<[f64; 2]>,
}
/// Handles, per axis (the last one for those behind it).
#[derive(Clone, Debug, Default)]
struct Ease {
    ox: Vec<f64>,
    oy: Vec<f64>,
    ix: Vec<f64>,
    iy: Vec<f64>,
}
fn floats(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().filter_map(number).take(4096).collect(),
        v => number(v).into_iter().collect(),
    }
}
fn pair(v: Option<&Value>) -> Option<[f64; 2]> {
    let f = floats(v?);
    (f.len() >= 2 && f[..2] != [0.0, 0.0]).then(|| [f[0], f[1]])
}
impl Ease {
    fn read(k: &serde_json::Map<String, Value>) -> Ease {
        let of = |h: &str, a: &str| k.get(h).and_then(|h| h.get(a)).map(floats).unwrap_or_default();
        Ease { ox: of("o", "x"), oy: of("o", "y"), ix: of("i", "x"), iy: of("i", "y") }
    }
    /// The share of the way at a share of the time, of one axis.
    fn at(&self, x: f64, axis: usize) -> f64 {
        let of = |v: &[f64], d: f64| v.get(axis).or(v.last()).copied().unwrap_or(d);
        let (x1, y1, x2, y2) = (of(&self.ox, 0.0).clamp(0.0, 1.0), of(&self.oy, 0.0), of(&self.ix, 1.0).clamp(0.0, 1.0), of(&self.iy, 1.0));
        if x1 == y1 && x2 == y2 {
            return x;
        }
        let b = |a: f64, c: f64, t: f64| ((1.0 - t) * 3.0 * a * (1.0 - t) + 3.0 * t * c * (1.0 - t)) * t + t * t * t;
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for _ in 0..52 {
            let m = (lo + hi) / 2.0;
            if b(x1, x2, m) < x { lo = m } else { hi = m }
        }
        b(y1, y2, (lo + hi) / 2.0)
    }
}
impl Prop {
    pub fn still(v: &[f64]) -> Prop {
        Prop { keys: vec![], still: v.to_vec() }
    }
    pub fn read(v: &Value, def: &[f64]) -> Prop {
        let Some(k) = v.get("k") else {
            // a number by itself
            let f = floats(v);
            return Prop::still(if f.is_empty() { def } else { &f });
        };
        let animated = k.as_array().is_some_and(|a| a.first().is_some_and(|x| x.get("t").is_some()));
        if !animated {
            let f = floats(k);
            return Prop::still(if f.is_empty() { def } else { &f });
        }
        let mut keys: Vec<Key> = vec![];
        for o in k.as_array().into_iter().flatten().filter_map(Value::as_object).take(MOST) {
            let s = o.get("s").map(floats).filter(|s| !s.is_empty());
            // (the last one of an old file has no value of its own: it is the end of the one before)
            let s = match (s, keys.last()) {
                (Some(s), _) => s,
                (None, Some(p)) => p.e.clone().unwrap_or_else(|| p.s.clone()),
                (None, None) => def.to_vec(),
            };
            keys.push(Key {
                t: num(o, "t").unwrap_or(0.0),
                s,
                e: o.get("e").map(floats).filter(|s| !s.is_empty()),
                hold: num(o, "h").is_some_and(|h| h != 0.0),
                ease: Ease::read(o),
                to: pair(o.get("to")),
                ti: pair(o.get("ti")),
            })
        }
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        Prop { keys, still: def.to_vec() }
    }
    /// The stretch of a moment, and how far it is into it (0..1); what is outside of the keyframes stands.
    fn stretch(&self, t: f64) -> Result<(&Key, &Key, f64), &Key> {
        let (first, last) = (&self.keys[0], &self.keys[self.keys.len() - 1]);
        if t <= first.t {
            return Err(first);
        }
        if t >= last.t {
            return Err(last);
        }
        let i = self.keys.partition_point(|k| k.t <= t) - 1;
        let (a, b) = (&self.keys[i], &self.keys[i + 1]);
        Ok((a, b, (t - a.t) / (b.t - a.t).max(1e-9)))
    }
    /// Every value that the file says (nothing of what lies between).
    pub fn written(&self) -> impl Iterator<Item = &[f64]> {
        let keys = self.keys.iter().flat_map(|k| [Some(&k.s), k.e.as_ref()]).flatten();
        keys.chain(self.keys.is_empty().then_some(&self.still)).map(Vec::as_slice)
    }
    pub fn at(&self, t: f64) -> Vec<f64> {
        if self.keys.is_empty() {
            return self.still.clone();
        }
        match self.stretch(t) {
            Err(k) => k.s.clone(),
            Ok((a, _, _)) if a.hold => a.s.clone(),
            Ok((a, b, u)) => {
                let end = a.e.as_ref().unwrap_or(&b.s);
                if let (true, true) = (a.to.is_some() || a.ti.is_some(), a.s.len() >= 2 && end.len() >= 2) {
                    let (p, _) = along([a.s[0], a.s[1]], a.to.unwrap_or_default(), a.ti.unwrap_or_default(), [end[0], end[1]], a.ease.at(u, 0));
                    return p.to_vec();
                }
                a.s.iter().enumerate().map(|(i, x)| x + (end.get(i).copied().unwrap_or(*x) - x) * a.ease.at(u, i)).collect()
            }
        }
    }
    pub fn num(&self, t: f64) -> f64 {
        self.at(t).first().copied().unwrap_or(0.0)
    }
    pub fn xy(&self, t: f64) -> [f64; 2] {
        let v = self.at(t);
        let x = v.first().copied().unwrap_or(0.0);
        [x, v.get(1).copied().unwrap_or(x)]
    }
    /// The direction of a move, degrees.
    pub fn heading(&self, t: f64) -> f64 {
        if self.keys.len() < 2 {
            return 0.0;
        }
        let (first, last) = (self.keys[0].t, self.keys[self.keys.len() - 1].t);
        let t = t.clamp(first + 1e-3, last - 1e-3);
        match self.stretch(t) {
            Ok((a, b, u)) if a.s.len() >= 2 && b.s.len() >= 2 && !a.hold => {
                let end = a.e.as_ref().unwrap_or(&b.s);
                let (_, d) = along([a.s[0], a.s[1]], a.to.unwrap_or_default(), a.ti.unwrap_or_default(), [end[0], end[1]], a.ease.at(u, 0));
                d[1].atan2(d[0]).to_degrees()
            }
            _ => 0.0,
        }
    }
}
/// A place on the curve of a move by its share of the length, and the direction there. Shares beyond the ends go on as the ends do.
fn along(a: [f64; 2], to: [f64; 2], ti: [f64; 2], b: [f64; 2], u: f64) -> ([f64; 2], [f64; 2]) {
    let straight = to == [0.0; 2] && ti == [0.0; 2];
    if straight {
        return ([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u], [b[0] - a[0], b[1] - a[1]]);
    }
    let (c, d) = ([a[0] + to[0], a[1] + to[1]], [b[0] + ti[0], b[1] + ti[1]]);
    let p = |t: f64| -> [f64; 2] {
        let r = 1.0 - t;
        std::array::from_fn(|i| r * r * r * a[i] + 3.0 * r * r * t * c[i] + 3.0 * r * t * t * d[i] + t * t * t * b[i])
    };
    const N: usize = 256;
    let (mut len, mut last, mut sum) = (vec![0.0f64; N + 1], a, 0.0);
    for (i, l) in len.iter_mut().enumerate().skip(1) {
        let q = p(i as f64 / N as f64);
        sum += (q[0] - last[0]).hypot(q[1] - last[1]);
        *l = sum;
        last = q
    }
    let want = u * sum;
    let i = len.partition_point(|l| *l <= want).clamp(1, N) - 1;
    let part = if len[i + 1] > len[i] { (want - len[i]) / (len[i + 1] - len[i]) } else { 0.0 };
    let (x, y) = (p(i as f64 / N as f64), p((i + 1) as f64 / N as f64));
    ([x[0] + (y[0] - x[0]) * part, x[1] + (y[1] - x[1]) * part], [y[0] - x[0], y[1] - x[1]])
}

/// An outline over time.
#[derive(Clone, Debug, Default)]
pub struct PathProp {
    keys: Vec<(f64, Vec<Path>, Option<Vec<Path>>, bool, Ease)>,
}
/// Points of one outline.
const POINTS: usize = 20_000;
fn path(v: &Value) -> Option<Path> {
    let o = v.as_object()?;
    let pts = |k: &str| -> Vec<[f64; 2]> {
        o.get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(POINTS)
            .map(|p| {
                let f = floats(p);
                [f.first().copied().unwrap_or(0.0), f.get(1).copied().unwrap_or(0.0)]
            })
            .collect()
    };
    let (v, i, t) = (pts("v"), pts("i"), pts("o"));
    let at = |l: &[[f64; 2]], k: usize| l.get(k).copied().unwrap_or([0.0; 2]);
    let nodes = v.iter().enumerate().map(|(k, p)| Node { p: *p, i: at(&i, k), o: at(&t, k) }).collect();
    let closed = o.get("c").is_some_and(|c| c.as_bool() == Some(true) || number(c).is_some_and(|x| x != 0.0));
    Some(Path { nodes, closed })
}
fn many(v: &Value) -> Vec<Path> {
    match v {
        Value::Array(a) => a.iter().filter_map(path).take(64).collect(),
        v => path(v).into_iter().collect(),
    }
}
impl PathProp {
    pub fn read(v: &Value) -> PathProp {
        let Some(k) = v.get("k") else { return PathProp { keys: vec![(0.0, many(v), None, true, Ease::default())] } };
        let animated = k.as_array().is_some_and(|a| a.first().is_some_and(|x| x.get("t").is_some()));
        if !animated {
            return PathProp { keys: vec![(0.0, many(k), None, true, Ease::default())] };
        }
        let mut keys: Vec<(f64, Vec<Path>, Option<Vec<Path>>, bool, Ease)> = vec![];
        for o in k.as_array().into_iter().flatten().filter_map(Value::as_object).take(MOST) {
            let s = o.get("s").map(many).filter(|s| !s.is_empty());
            let s = match (s, keys.last()) {
                (Some(s), _) => s,
                (None, Some(p)) => p.2.clone().unwrap_or_else(|| p.1.clone()),
                (None, None) => vec![],
            };
            keys.push((num(o, "t").unwrap_or(0.0), s, o.get("e").map(many).filter(|s| !s.is_empty()), num(o, "h").is_some_and(|h| h != 0.0), Ease::read(o)))
        }
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        PathProp { keys }
    }
    pub fn at(&self, t: f64) -> Vec<Path> {
        let k = &self.keys;
        let (Some(first), Some(last)) = (k.first(), k.last()) else { return vec![] };
        if t <= first.0 {
            return first.1.clone();
        }
        if t >= last.0 {
            return last.1.clone();
        }
        let i = k.partition_point(|x| x.0 <= t) - 1;
        let (a, b) = (&k[i], &k[i + 1]);
        if a.3 {
            return a.1.clone();
        }
        let u = a.4.at((t - a.0) / (b.0 - a.0).max(1e-9), 0);
        let end = a.2.as_ref().unwrap_or(&b.1);
        let mix = |x: [f64; 2], y: [f64; 2]| [x[0] + (y[0] - x[0]) * u, x[1] + (y[1] - x[1]) * u];
        let one = |p: &Path, q: &Path| Path {
            // (as many points as both have)
            nodes: p.nodes.iter().zip(&q.nodes).map(|(x, y)| Node { p: mix(x.p, y.p), i: mix(x.i, y.i), o: mix(x.o, y.o) }).collect(),
            closed: p.closed,
        };
        a.1.iter().zip(end).map(|(p, q)| one(p, q)).collect()
    }
}
