//! Outlines that flow between shape nodes: things that are moved as one, several of them, two joined by an operation.
use super::outline::{self, Line, P};
use crate::text_ffi::{Face, Typeset};
use crate::titles_area::Seg;
use crate::*;

/// Outlines of one node.
pub(crate) const MOST: usize = 4096;
/// Comparisons that what bounds an outline may cost, and lines that one is drawn of: a second or two. (The thread that renders cannot be stopped in it.)
pub(crate) const WORK: u64 = 100_000_000;
pub(crate) const MOST_LINES: usize = 2_000_000;
/// One thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Item {
    pub lines: Vec<Line>,
    pub even_odd: bool,
    pub weight: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Geo {
    Item(Item),
    Many(Vec<Geo>),
    /// In the order of `px_combine`: add, subtract, intersect, exclude.
    Bool(i32, Arc<Geo>, Arc<Geo>),
}
impl Default for Geo {
    fn default() -> Self {
        Geo::Many(vec![])
    }
}
pub(crate) struct Jitter {
    pub position: [f64; 2],
    pub rotation: f64,
    pub scale: f64,
    pub points: f64,
    pub seed: u32,
}
impl Geo {
    pub fn item(lines: Vec<Line>) -> Geo {
        Geo::Item(Item { lines, even_odd: false, weight: 1.0 })
    }
    /// The things of it, however they lie inside each other.
    pub fn flat(self) -> Geo {
        fn go(g: Geo, out: &mut Vec<Geo>) {
            match g {
                Geo::Many(v) => v.into_iter().for_each(|g| go(g, out)),
                g => out.push(g),
            }
        }
        let mut v = vec![];
        go(self, &mut v);
        Geo::Many(v)
    }
    pub fn count(&self) -> usize {
        match self {
            Geo::Item(_) => 1,
            Geo::Many(v) => v.iter().map(Geo::count).sum(),
            Geo::Bool(_, a, b) => a.count() + b.count(),
        }
    }
    pub fn mapped(&self, m: &Mat3) -> Geo {
        match self {
            Geo::Item(i) => Geo::Item(Item { lines: i.lines.iter().map(|l| moved(l, m)).collect(), ..*i }),
            Geo::Many(v) => Geo::Many(v.iter().map(|g| g.mapped(m)).collect()),
            Geo::Bool(op, a, b) => Geo::Bool(*op, Arc::new(a.mapped(m)), Arc::new(b.mapped(m))),
        }
    }
    fn lines(&self) -> Vec<&Line> {
        match self {
            Geo::Item(i) => i.lines.iter().collect(),
            Geo::Many(v) => v.iter().flat_map(Geo::lines).collect(),
            Geo::Bool(_, a, b) => [a.lines(), b.lines()].concat(),
        }
    }
    /// How many comparisons `bounds` makes of it, at most about.
    pub fn work(&self) -> u64 {
        let size = |g: &Geo| g.lines().iter().map(|l| l.pts.len() as u64).sum::<u64>();
        match self {
            Geo::Item(i) if i.lines.len() > 1 => 2 * size(self).pow(2),
            Geo::Item(_) => 0,
            Geo::Many(v) => v.iter().map(Geo::work).fold(0, u64::saturating_add),
            Geo::Bool(_, a, b) => a.work().saturating_add(b.work()).saturating_add(4 * size(a).saturating_mul(size(b))),
        }
    }
    /// Every thing of it counts whole.
    fn full(&self) -> bool {
        match self {
            Geo::Item(i) => i.weight == 1.0,
            Geo::Many(v) => v.iter().all(Geo::full),
            Geo::Bool(_, a, b) => a.full() && b.full(),
        }
    }
    /// Two that are joined by an operation as one thing, where that is little work.
    pub fn one(&self) -> Option<Item> {
        (self.full() && self.work() <= WORK / 1000).then(|| Item { lines: self.bounds(), even_odd: true, weight: 1.0 })
    }
    /// The middle of the box of it.
    fn middle(&self) -> P {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for q in self.lines().iter().flat_map(|l| &l.pts) {
            b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]
        }
        if b[0] > b[2] { [0.0; 2] } else { [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5] }
    }
    /// Where its things are.
    pub fn middles(&self) -> Vec<P> {
        match self {
            Geo::Many(v) => v.iter().flat_map(Geo::middles).collect(),
            g => vec![g.middle()],
        }
    }
    fn inside(&self, p: P) -> bool {
        match self {
            Geo::Item(i) => {
                let n: i32 = i.lines.iter().filter(|l| l.pts.len() > 2).map(|l| winding(l, p)).sum();
                if i.even_odd { n % 2 != 0 } else { n != 0 }
            }
            Geo::Many(v) => v.iter().any(|g| g.inside(p)),
            Geo::Bool(op, a, b) => {
                let (a, b) = (a.inside(p), b.inside(p));
                match op {
                    0 => a || b,
                    1 => a && !b,
                    2 => a && b,
                    _ => a != b,
                }
            }
        }
    }
    /// What bounds it, as lines.
    fn bounds(&self) -> Vec<Line> {
        match self {
            Geo::Item(i) if i.lines.len() > 1 => rim(&i.lines, self),
            Geo::Item(i) => i.lines.clone(),
            Geo::Many(v) => v.iter().flat_map(Geo::bounds).collect(),
            Geo::Bool(op, a, b) => {
                let (x, y) = (a.bounds(), b.bounds());
                let (keep_x, keep_y): (Option<bool>, Option<bool>) = match op {
                    0 => (Some(false), Some(false)),
                    1 => (Some(false), Some(true)),
                    2 => (Some(true), Some(true)),
                    _ => (None, None),
                };
                let mut out = cut(&x, &y, b, keep_x);
                out.extend(cut(&y, &x, a, keep_y));
                joined(out)
            }
        }
    }
    /// Its outline, drawn by `pen`. `plain`: that of every line of it, whatever lies inside of what.
    pub fn outlined(&self, pen: &dyn Fn(&Line) -> Vec<Vec<P>>, plain: bool) -> Geo {
        match self {
            Geo::Many(v) => Geo::Many(v.iter().map(|g| g.outlined(pen, plain)).collect()),
            g if plain => Geo::item(g.lines().into_iter().flat_map(pen).map(Line::closed).collect()),
            g => Geo::item(g.bounds().iter().flat_map(pen).map(Line::closed).collect()),
        }
    }
    /// Every thing of it somewhere else, by the numbers of its seed.
    pub fn jittered(&self, j: &Jitter) -> Geo {
        let v = match self.clone().flat() {
            Geo::Many(v) => v,
            g => vec![g],
        };
        let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
        Geo::Many(
            v.iter()
                .enumerate()
                .map(|(i, g)| {
                    let r = |k: u32| pn_model::pixel_code::rand([i as f64, k as f64, j.seed as f64]) * 2.0 - 1.0;
                    let c = g.middle();
                    let (a, s) = (r(2) * j.rotation, (1.0 + r(3) * j.scale).max(0.0));
                    let m = tr(c[0] + r(0) * j.position[0], c[1] + r(1) * j.position[1])
                        .mul(&Mat3([a.cos() * s, -a.sin() * s, 0., a.sin() * s, a.cos() * s, 0., 0., 0., 1.]))
                        .mul(&tr(-c[0], -c[1]));
                    let g = g.mapped(&m);
                    if j.points <= 0.0 {
                        return g;
                    }
                    let mut k = 0u32;
                    g.each_point(&mut |q| {
                        let r = |c: u32| pn_model::pixel_code::rand([i as f64, (16 + 2 * k + c) as f64, j.seed as f64 + 10_000.0]) * 2.0 - 1.0;
                        let p = [q[0] + r(0) * j.points, q[1] + r(1) * j.points];
                        k += 1;
                        p
                    })
                })
                .collect(),
        )
    }
    fn each_point(&self, f: &mut dyn FnMut(P) -> P) -> Geo {
        match self {
            Geo::Item(i) => Geo::Item(Item { lines: i.lines.iter().map(|l| Line { pts: l.pts.iter().map(|p| f(*p)).collect(), ..l.clone() }).collect(), ..*i }),
            Geo::Many(v) => Geo::Many(v.iter().map(|g| g.each_point(f)).collect()),
            Geo::Bool(op, a, b) => Geo::Bool(*op, Arc::new(a.each_point(f)), Arc::new(b.each_point(f))),
        }
    }
}
fn moved(l: &Line, m: &Mat3) -> Line {
    Line {
        pts: l
            .pts
            .iter()
            .map(|q| {
                let r = m.apply([q[0], q[1], 1.0]);
                [r[0] / r[2], r[1] / r[2]]
            })
            .collect(),
        ..l.clone()
    }
}
/// How often a closed line goes around a place.
fn winding(l: &Line, p: P) -> i32 {
    let n = l.pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (l.pts[i], l.pts[(i + 1) % n]);
            let side = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            if a[1] <= p[1] && b[1] > p[1] && side > 0.0 {
                1
            } else if a[1] > p[1] && b[1] <= p[1] && side < 0.0 {
                -1
            } else {
                0
            }
        })
        .sum()
}
/// The lines of one thing without what lies inside of it (letters are drawn of parts that lie over each other).
fn rim(lines: &[Line], of: &Geo) -> Vec<Line> {
    if lines.iter().any(|l| !l.closed) {
        return lines.to_vec();
    }
    let pieces: Vec<Vec<Line>> = (0..lines.len())
        .map(|i| {
            let others: Vec<Line> = lines.iter().enumerate().filter(|x| x.0 != i).map(|x| x.1.clone()).collect();
            let side = |p: P, d: P| {
                let n = outline::mul([-d[1], d[0]], 1e-4 / outline::len(d).max(1e-12));
                of.inside(outline::add(p, n)) != of.inside(outline::sub(p, n))
            };
            pieces_of(&lines[i], &others, &side)
        })
        .collect();
    joined(pieces.concat())
}
/// Open pieces whose ends meet are one line; a line that comes back to its beginning is closed.
fn joined(lines: Vec<Line>) -> Vec<Line> {
    let near = |a: P, b: P| outline::len(outline::sub(a, b)) < 1e-6;
    let (mut out, mut open): (Vec<Line>, Vec<Line>) = lines.into_iter().partition(|l| l.closed || l.pts.len() < 2);
    while let Some(mut l) = open.pop() {
        loop {
            let end = l.pts[l.pts.len() - 1];
            if l.pts.len() > 2 && near(end, l.pts[0]) {
                l.pts.pop();
                l.closed = true;
                break;
            }
            let next = open.iter().position(|o| near(o.pts[0], end)).map(|i| (i, false)).or_else(|| open.iter().position(|o| near(o.pts[o.pts.len() - 1], end)).map(|i| (i, true)));
            let Some((i, back)) = next else { break };
            let mut o = open.swap_remove(i);
            if back {
                o.pts.reverse()
            }
            l.pts.extend(o.pts.into_iter().skip(1))
        }
        out.push(l)
    }
    out
}
/// The pieces of lines that lie inside (or outside) of something; None: all of them, cut where they meet its lines.
fn cut(lines: &[Line], other: &[Line], of: &Geo, keep: Option<bool>) -> Vec<Line> {
    let Some(keep) = keep else { return lines.to_vec() };
    lines.iter().flat_map(|l| pieces_of(l, other, &|p, _| of.inside(p) == keep)).collect()
}
/// The pieces of a line, cut where it meets others, whose middles (and directions there) are wanted.
fn pieces_of(l: &Line, other: &[Line], wanted: &dyn Fn(P, P) -> bool) -> Vec<Line> {
    let segs: Vec<(P, P)> = other.iter().flat_map(|l| { let n = l.pts.len(); (0..if l.closed { n } else { n.saturating_sub(1) }).map(move |i| (l.pts[i], l.pts[(i + 1) % n])) }).collect();
    let n = l.pts.len();
    let m = if l.closed { n } else { n.saturating_sub(1) };
    let mut pieces: Vec<(Vec<P>, bool)> = vec![];
    let mut whole = true;
    for i in 0..m {
        let (a, b) = (l.pts[i], l.pts[(i + 1) % n]);
        let d = outline::sub(b, a);
        let mut at = vec![0.0, 1.0];
        for (c, e) in &segs {
            // (far away from each other)
            if c[0].max(e[0]) < a[0].min(b[0]) || c[0].min(e[0]) > a[0].max(b[0]) || c[1].max(e[1]) < a[1].min(b[1]) || c[1].min(e[1]) > a[1].max(b[1]) {
                continue;
            }
            let f = outline::sub(*e, *c);
            let det = d[0] * f[1] - d[1] * f[0];
            if det.abs() < 1e-12 {
                continue;
            }
            let g = outline::sub(*c, a);
            let (t, s) = ((g[0] * f[1] - g[1] * f[0]) / det, (g[0] * d[1] - g[1] * d[0]) / det);
            if t > 1e-9 && t < 1.0 - 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&s) {
                at.push(t)
            }
        }
        at.sort_by(f64::total_cmp);
        for w in at.windows(2).filter(|w| w[1] - w[0] > 1e-9) {
            let on = |t: f64| if t <= 0.0 { a } else if t >= 1.0 { b } else { outline::add(a, outline::mul(d, t)) };
            if !wanted(on((w[0] + w[1]) * 0.5), d) {
                whole = false;
                pieces.push((vec![], false));
                continue;
            }
            match pieces.last_mut().filter(|p| p.1) {
                Some(p) => p.0.push(on(w[1])),
                None => pieces.push((vec![on(w[0]), on(w[1])], true)),
            }
        }
    }
    if whole {
        return vec![l.clone()];
    }
    let mut kept: Vec<Vec<P>> = pieces.into_iter().filter(|p| p.1).map(|p| p.0).collect();
    // around the beginning of a closed line a piece goes on
    if l.closed && kept.len() > 1 {
        let near = |a: P, b: P| outline::len(outline::sub(a, b)) < 1e-9;
        let (first, last) = (kept[0][0], *kept[kept.len() - 1].last().unwrap_or(&[0.0; 2]));
        if near(first, last) {
            let mut x = kept.pop().unwrap_or_default();
            x.extend(kept[0].iter().skip(1));
            kept[0] = x
        }
    }
    kept.into_iter().filter(|p| p.len() > 1).map(|pts| Line { pts, closed: false, feather: vec![] }).collect()
}
/// How long a line is.
pub(crate) fn length(l: &Line) -> f64 {
    let n = l.pts.len();
    (0..if l.closed { n } else { n.saturating_sub(1) }).map(|i| outline::len(outline::sub(l.pts[(i + 1) % n], l.pts[i]))).sum()
}
/// The part of a line between two places along it, with what stands at its points.
pub(crate) fn part(l: &Line, from: f64, to: f64) -> Line {
    let n = l.pts.len();
    let mut out = Line::default();
    let mut at = 0.0;
    let f = |i: usize| l.feather.get(i % n).copied().unwrap_or([0.0; 2]);
    let mut put = |p: P, x: [f64; 2]| {
        out.pts.push(p);
        out.feather.push(x)
    };
    for i in 0..if l.closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (l.pts[i], l.pts[(i + 1) % n]);
        let d = outline::len(outline::sub(b, a));
        let mix = |t: f64| (outline::add(a, outline::mul(outline::sub(b, a), t)), [0, 1].map(|c| f(i)[c] + (f(i + 1)[c] - f(i)[c]) * t));
        if d > 0.0 && at + d > from && at < to {
            let (x, y) = (((from - at) / d).max(0.0), ((to - at) / d).min(1.0));
            let (p, v) = mix(x);
            if x > 0.0 || at <= from {
                put(p, v)
            }
            let (p, v) = mix(y);
            put(p, v)
        }
        at += d
    }
    out
}
/// The outlines of a text, one thing for every glyph, lines below each other, centred on (0, 0). `k`: px of a unit of the face.
pub(crate) fn text(s: &str, face: &Face, k: f64, tracking: f64, tol: f64) -> Vec<Vec<Line>> {
    let m = face.metrics();
    let rows: Vec<&str> = s.lines().collect();
    let high = (m.ascent + m.descent) as f64;
    let mut out = vec![];
    for (row, t) in rows.iter().enumerate() {
        let set = Typeset::new(t, face, &[], &crate::text_ffi::language(t), true);
        let line = set.line(0..set.len16);
        let em = face.size() as f64;
        let mut glyphs: Vec<(Vec<Line>, f64)> = vec![];
        let count: usize = line.runs.iter().map(|r| r.glyphs.len()).sum();
        let wide = line.width as f64 + tracking * em * count.saturating_sub(1) as f64;
        let mut i = 0;
        for r in &line.runs {
            for g in &r.glyphs {
                let shift = tracking * em * i as f64;
                i += 1;
                let lines = flattened(&r.face.glyph_outline(g.gid), tol / k);
                if !lines.is_empty() {
                    glyphs.push((lines, g.x as f64 + shift))
                }
            }
        }
        // the middle of the capitals of the middle line is the middle
        let base = (row as f64 - (rows.len() as f64 - 1.0) * 0.5) * high + m.cap as f64 * 0.5;
        for (lines, x) in glyphs {
            let place = |q: &P| [(q[0] + x - wide * 0.5) * k, (base - q[1]) * k];
            out.push(lines.iter().map(|l| Line { pts: l.pts.iter().map(place).collect(), ..l.clone() }).collect())
        }
    }
    out
}
/// Outlines of a glyph as lines (y up).
pub(crate) fn flattened(v: &[Seg], tol: f64) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    let mut now: Vec<P> = vec![];
    let end = |now: &mut Vec<P>, out: &mut Vec<Line>| {
        if now.len() > 2 {
            let mut pts = std::mem::take(now);
            if outline::len(outline::sub(pts[0], pts[pts.len() - 1])) < 1e-9 {
                pts.pop();
            }
            out.push(Line::closed(pts))
        }
        now.clear()
    };
    for s in v {
        let last = now.last().copied().unwrap_or([0.0; 2]);
        match s {
            Seg::Move(p) => {
                end(&mut now, &mut out);
                now.push(*p)
            }
            Seg::Line(p) => now.push(*p),
            Seg::Quad(c, p) => {
                let h = |a: P, c: P| [a[0] + (c[0] - a[0]) * 2.0 / 3.0, a[1] + (c[1] - a[1]) * 2.0 / 3.0];
                now.extend(outline::curve(last, h(last, *c), h(*p, *c), *p, tol))
            }
            Seg::Cubic(c, d, p) => now.extend(outline::curve(last, *c, *d, *p, tol)),
            Seg::Close => end(&mut now, &mut out),
        }
    }
    end(&mut now, &mut out);
    out
}
/// The radius of a round dot in its cell (the cell is 1) for a share 0..1 of ink, 256 of them, four to a row: the area of a disc, cut at the cell.
pub(crate) fn dots() -> Vec<[f32; 4]> {
    static T: OnceLock<Vec<[f32; 4]>> = OnceLock::new();
    T.get_or_init(|| {
        let area = |r: f64| {
            let whole = std::f64::consts::PI * r * r;
            if r <= 0.5 {
                return whole;
            }
            // four segments lie outside
            let a = 2.0 * (0.5 / r).min(1.0).acos();
            whole - 4.0 * 0.5 * r * r * (a - a.sin())
        };
        let v: Vec<f32> = (0..256)
            .map(|i| {
                let want = i as f64 / 255.0;
                let (mut lo, mut hi) = (0.0, std::f64::consts::FRAC_1_SQRT_2);
                for _ in 0..60 {
                    let m = (lo + hi) * 0.5;
                    if area(m) < want { lo = m } else { hi = m }
                }
                lo as f32
            })
            .collect();
        v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
    })
    .clone()
}
