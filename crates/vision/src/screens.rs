//! Screens in a picture: flat things with four corners that show something that can be made out, in a frame that is darker than that and than what is around
//! (in the dark the dark around it is as good), or in a light one of one brightness all around a page, a table, a chat. Shop windows, lit signs and framed
//! pictures may look like that too: the review says which are none. Of other flat things that show something nobody can say by a picture whether they are
//! screens without a frame, or white ones around a white page, or sheets of paper, posters, signs: they are given as what may be one (`flats`).
use crate::apple;
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::Result;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Screen {
    /// Corners in reading order, with their frame.
    pub quad: [[f32; 2]; 4],
    pub bounds: Box2,
    /// 0..1: how much it looks like one; below `SURE` it may be a sheet of paper, a poster or a sign as well.
    pub confidence: f32,
}
pub const SURE: f32 = 0.5;
/// Smallest side that is looked for, share of the smaller side of the picture.
pub const SMALLEST: f32 = 0.08;

/// The luminance of a picture, 0..1, by place.
struct Light {
    w: usize,
    h: usize,
    v: Vec<f32>,
    rgb: Vec<u8>,
}
impl Light {
    fn of(p: &Picture) -> Light {
        let rgb = p.rgb();
        let v = rgb.chunks_exact(3).map(|c| (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0).collect();
        Light { w: p.w as usize, h: p.h as usize, v, rgb }
    }
    /// None: outside of the picture.
    fn at(&self, q: [f32; 2]) -> Option<f32> {
        let (x, y) = ((q[0] * self.w as f32).floor(), (q[1] * self.h as f32).floor());
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h).then(|| self.v[y as usize * self.w + x as usize])
    }
}
impl Light {
    fn color(&self, q: [f32; 2]) -> Option<[f32; 3]> {
        let (x, y) = ((q[0] * self.w as f32).floor(), (q[1] * self.h as f32).floor());
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h)
            .then(|| std::array::from_fn(|k| self.rgb[(y as usize * self.w + x as usize) * 3 + k] as f32 / 255.0))
    }
}
/// A place of the quad: (0, 0) its first corner, (1, 1) its third; beyond it outside.
fn place(q: &[[f32; 2]; 4], u: f32, v: f32) -> [f32; 2] {
    [0, 1].map(|k| q[0][k] * (1.0 - u) * (1.0 - v) + q[1][k] * u * (1.0 - v) + q[2][k] * u * v + q[3][k] * (1.0 - u) * v)
}
fn middle(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}
/// How bright what it shows is (a tenth of it is lighter than this). None: most of it is not in the picture, or it is off and shows nothing.
fn shows(l: &Light, q: &[[f32; 2]; 4]) -> Option<f32> {
    const N: usize = 24;
    let mut inside = vec![];
    for j in 0..N {
        for i in 0..N {
            let (u, v) = (0.12 + 0.76 * (i as f32 + 0.5) / N as f32, 0.12 + 0.76 * (j as f32 + 0.5) / N as f32);
            inside.extend(l.at(place(q, u, v)));
        }
    }
    if (inside.len() as f32) < 0.5 * (N * N) as f32 {
        return None;
    }
    inside.sort_by(f32::total_cmp);
    Some(inside[(inside.len() * 9 / 10).min(inside.len() - 1)]).filter(|h| *h >= 0.09)
}
/// How much four corners look like a screen in a dark frame: 0 not at all.
fn glows(l: &Light, q: &[[f32; 2]; 4], high: f32) -> f32 {
    // what lies along each side, from well inside to well outside
    let band = |side: usize, off: f32| -> Option<f32> {
        let v: Vec<f32> = (0..20)
            .filter_map(|k| {
                let t = 0.1 + 0.8 * (k as f32 + 0.5) / 20.0;
                let (u, v) = match side {
                    0 => (t, off),
                    1 => (1.0 - off, t),
                    2 => (t, 1.0 - off),
                    _ => (off, t),
                };
                l.at(place(q, u, v))
            })
            .collect();
        (v.len() >= 10).then(|| middle(v)).flatten()
    };
    let (mut framed, mut sides) = (0, 0);
    for side in 0..4 {
        let out = [-0.12, -0.18, -0.24].iter().filter_map(|o| band(side, *o)).collect::<Vec<_>>();
        let Some(out) = middle(out) else { continue };
        sides += 1;
        let edge = (-5..=5).filter_map(|k| band(side, k as f32 * 0.016)).fold(f32::MAX, f32::min);
        // a dark frame between what it shows and what is behind it
        framed += (edge < 0.5 * high && edge < 0.75 * out.max(0.12) && edge < 0.3) as usize;
    }
    if sides < 2 {
        return 0.0;
    }
    let framed = framed as f32 / sides as f32;
    // a flat thing shows nothing: a window with light behind it, a sign from afar
    let (sharp, fine) = looks(l, q);
    if fine < 0.012 {
        return 0.0;
    }
    // framed on nearly all sides. What is out of focus is not read (sides that cannot be told from what is around them say nothing)
    if framed >= 0.74 && (sharp == 0.0 || sharp >= 0.6) { 0.6 + 0.4 * framed } else { 0.0 }
}
fn sides(l: &Light, q: &[[f32; 2]; 4]) -> [f32; 2] {
    let d = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]) * l.w as f32).hypot((a[1] - b[1]) * l.h as f32);
    [0.5 * (d(q[0], q[1]) + d(q[3], q[2])), 0.5 * (d(q[1], q[2]) + d(q[0], q[3]))]
}
/// How sharp its sides are and how much fine there is in it: (the share of the step across a side that lies within two points, the spread of what is within
/// four points, of what it shows).
fn looks(l: &Light, q: &[[f32; 2]; 4]) -> (f32, f32) {
    let px = |p: [f32; 2]| [p[0] * l.w as f32, p[1] * l.h as f32];
    let c: Vec<[f32; 2]> = q.iter().map(|p| px(*p)).collect();
    let mut steps = vec![];
    for side in 0..4 {
        let (a, b) = (c[side], c[(side + 1) % 4]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]).max(1.0);
        let n = [-d[1] / len, d[0] / len];
        for k in 0..12 {
            let t = 0.12 + 0.76 * (k as f32 + 0.5) / 12.0;
            let p = [a[0] + d[0] * t, a[1] + d[1] * t];
            let line: Vec<f32> =
                (-12..=12).filter_map(|o| l.at([(p[0] + n[0] * o as f32) / l.w as f32, (p[1] + n[1] * o as f32) / l.h as f32])).collect();
            if line.len() < 20 {
                continue;
            }
            let (lo, hi) = line.iter().fold((f32::MAX, f32::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
            if hi - lo < 0.03 {
                steps.push(0.0);
                continue;
            }
            steps.push(line.windows(3).map(|w| (w[2] - w[0]).abs()).fold(0.0, f32::max) / (hi - lo));
        }
    }
    let sharp = middle(steps).unwrap_or(0.0);
    let mut fine = vec![];
    // (well inside: corners lie up to a dozen points from where they are said to be)
    let [a, b] = sides(l, q).map(|d| (18.0 / d.max(1.0)).clamp(0.1, 0.35));
    for j in 0..40 {
        for i in 0..40 {
            let p = px(place(q, a + (1.0 - 2.0 * a) * (i as f32 + 0.5) / 40.0, b + (1.0 - 2.0 * b) * (j as f32 + 0.5) / 40.0));
            let v: Vec<f32> = [(0, 0), (-4, 0), (4, 0), (0, -4), (0, 4)]
                .iter()
                .filter_map(|o| l.at([(p[0] + o.0 as f32) / l.w as f32, (p[1] + o.1 as f32) / l.h as f32]))
                .collect();
            if v.len() == 5 {
                let d = v[0] - (v[1] + v[2] + v[3] + v[4]) * 0.25;
                fine.push(d * d);
            }
        }
    }
    (sharp, (fine.iter().sum::<f32>() / fine.len().max(1) as f32).sqrt())
}
/// Places across a side, from `reach` points inside of it to as many outside: its brightness or colour by `at`; none where it leaves the picture.
fn across<T>(l: &Light, q: &[[f32; 2]; 4], side: usize, t: f32, reach: i32, at: impl Fn([f32; 2]) -> Option<T>) -> Option<Vec<T>> {
    let px = |p: [f32; 2]| [p[0] * l.w as f32, p[1] * l.h as f32];
    let (a, b) = (px(q[side]), px(q[(side + 1) % 4]));
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]).max(1.0);
    let n = [-d[1] / len, d[0] / len];
    let p = [a[0] + d[0] * t, a[1] + d[1] * t];
    (-reach..=reach).map(|o| at([(p[0] + n[0] * o as f32) / l.w as f32, (p[1] + n[1] * o as f32) / l.h as f32])).collect()
}
/// A frame of one brightness, whatever it is: what lies between two steps of a line across a side. How much of the way around it is there with the same
/// brightness, and how thick it is in points.
fn ring(l: &Light, q: &[[f32; 2]; 4]) -> (f32, f32) {
    let [a, b] = sides(l, q);
    let reach = (0.12 * a.min(b)).clamp(8.0, 60.0) as i32;
    // of every line across: (brightness, thickness) of what lies between two steps
    let mut lines: Vec<Vec<(f32, f32)>> = vec![];
    for (side, k) in (0..4).flat_map(|s| (0..24).map(move |k| (s, k))) {
        let Some(v) = across(l, q, side, 0.12 + 0.76 * (k as f32 + 0.5) / 24.0, reach, |p| l.at(p)) else { continue };
        let (mut runs, mut i) = (vec![], 0);
        while i < v.len() {
            let (mut j, mut lo, mut hi) = (i + 1, v[i], v[i]);
            while j < v.len() && (v[j] - v[j - 1]).abs() < 0.03 && hi.max(v[j]) - lo.min(v[j]) < 0.06 {
                (lo, hi) = (lo.min(v[j]), hi.max(v[j]));
                j += 1;
            }
            // (the points of a step are no run, and what goes on beyond the line is no frame)
            if j - i >= 2 && i > 0 && j < v.len() {
                runs.push((0.5 * (lo + hi), (j - i) as f32));
            }
            i = j;
        }
        lines.push(runs);
    }
    // (two sides are seen at least)
    if lines.len() < 40 {
        return (0.0, 0.0);
    }
    let mut best = (0.0, 0.0);
    for k in 0..=50 {
        let c = k as f32 / 50.0;
        let t: Vec<f32> = lines.iter().filter_map(|r| r.iter().filter(|x| (x.0 - c).abs() < 0.04).map(|x| x.1).reduce(f32::max)).collect();
        let share = t.len() as f32 / lines.len() as f32;
        if share > best.0 {
            best = (share, middle(t).unwrap_or(0.0));
        }
    }
    best
}
/// How straight its sides are, 0..1: the share of lines across a side that go over a step (of brightness or colour) on one line, more than on any other line
/// beside it. Rocks, water and leaves have steps everywhere.
fn straight(l: &Light, q: &[[f32; 2]; 4]) -> f32 {
    const N: usize = 32;
    let mut sides = vec![];
    for side in 0..4 {
        // (along, across)
        let (mut steps, mut lines): (Vec<(f32, f32)>, usize) = (vec![], 0);
        for k in 0..N {
            let t = 0.08 + 0.84 * (k as f32 + 0.5) / N as f32;
            let Some(v) = across(l, q, side, t, 12, |p| l.color(p)) else { continue };
            lines += 1;
            let g: Vec<f32> = v.windows(3).map(|w| (0..3).map(|c| (w[2][c] - w[0][c]).abs()).fold(0.0, f32::max)).collect();
            let at = |i: usize| g.get(i).copied().unwrap_or(0.0);
            steps.extend(
                (0..g.len()).filter(|i| g[*i] >= 0.05 && g[*i] >= at(i + 1) && (*i == 0 || g[*i] > g[i - 1])).map(|i| (t, i as f32 - 11.0)),
            );
        }
        if lines < N / 2 {
            continue;
        }
        let on = |a: i32, b: i32| {
            let (mut n, mut last) = (0i32, -1.0);
            for x in steps.iter().filter(|x| (x.1 - (a as f32 + (b - a) as f32 * x.0)).abs() <= 1.5) {
                n += (x.0 != last) as i32;
                last = x.0;
            }
            n
        };
        let best = (-10..=10).flat_map(|a| (-10..=10).map(move |b| (a, b))).map(|(a, b)| on(a, b)).max().unwrap_or(0);
        let mut beside: Vec<i32> = (-10..=10).map(|a| on(a, a)).collect();
        beside.sort();
        sides.push((best - beside[10]).max(0) as f32 / lines as f32);
    }
    if sides.len() < 2 { 0.0 } else { sides.iter().sum::<f32>() / sides.len() as f32 }
}
/// How much of what it shows is thin: the share of places that are lighter or darker than both of those a little way off (a fortieth of its size), side by side or
/// one above the other. Pages, tables and chats have many, the large letters of a sign and pictures few.
fn written(l: &Light, q: &[[f32; 2]; 4]) -> f32 {
    const N: usize = 60;
    let [a, b] = sides(l, q);
    let o = (0.025 * (a * b).sqrt()).max(2.0);
    let (mut n, mut all) = (0, 0);
    for k in 0..N * N {
        let p = place(q, 0.1 + 0.8 * ((k % N) as f32 + 0.5) / N as f32, 0.1 + 0.8 * ((k / N) as f32 + 0.5) / N as f32);
        let at = |dx: f32, dy: f32| l.at([p[0] + dx / l.w as f32, p[1] + dy / l.h as f32]);
        let (Some(v), Some(x0), Some(x1), Some(y0), Some(y1)) = (at(0.0, 0.0), at(-o, 0.0), at(o, 0.0), at(0.0, -o), at(0.0, o)) else {
            continue;
        };
        all += 1;
        let thin = |p: f32, q: f32| (v - p).signum() == (v - q).signum() && (v - p).abs().min((v - q).abs()) > 0.12;
        n += (thin(x0, x1) || thin(y0, y1)) as usize;
    }
    n as f32 / all.max(1) as f32
}
/// (Drawn here: chats have 0.07 and more, pages and tables 0.14, films 0.01, signs of four letters less than that.)
const WRITTEN: f32 = 0.04;
/// How much a flat thing without a dark frame looks like a screen: 0 not at all.
fn pale(l: &Light, q: &[[f32; 2]; 4]) -> f32 {
    let (sharp, fine) = looks(l, q);
    if fine < 0.012 || sharp < 0.4 && sharp > 0.0 || straight(l, q) < 0.6 {
        return 0.0;
    }
    let [a, b] = sides(l, q);
    let (around, thick) = ring(l, q);
    if around >= 0.8 && thick >= 3.0 && thick <= 0.1 * a.min(b) && written(l, q) >= WRITTEN { 0.3 + 0.4 * around } else { 0.3 }
}
/// The screens of a picture, the largest first; of those that lie in one another (a frame and what is in it) the outer one.
pub fn screens(p: &Picture) -> Result<Vec<Screen>> {
    Ok(flats(p)?.into_iter().filter(|s| s.confidence >= SURE).collect())
}
/// The same with what may be one (a confidence below `SURE`).
pub fn flats(p: &Picture) -> Result<Vec<Screen>> {
    let l = Light::of(p);
    let mut v: Vec<Screen> = vec![];
    for (quad, sure) in apple::rectangles(p, SMALLEST)? {
        let [a, b] = sides(&l, &quad);
        // (a telephone is the longest)
        let like = (0.36..2.8).contains(&(a / b.max(1.0))) && a.min(b) >= SMALLEST * l.w.min(l.h) as f32;
        if !like {
            continue;
        }
        let Some(high) = shows(&l, &quad) else { continue };
        let confidence = match glows(&l, &quad, high) {
            k if k > 0.0 => (k * sure.clamp(0.0, 1.0).max(0.5)).max(SURE),
            _ => pale(&l, &quad),
        };
        if confidence <= 0.0 {
            continue;
        }
        let (x0, y0) = quad.iter().fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p[0]), a.1.min(p[1])));
        let (x1, y1) = quad.iter().fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p[0]), a.1.max(p[1])));
        v.push(Screen { quad, bounds: Box2::new(x0, y0, x1 - x0, y1 - y0), confidence });
    }
    v.sort_by(|a, b| b.bounds.area().total_cmp(&a.bounds.area()));
    let mut out: Vec<Screen> = vec![];
    for x in v.iter().filter(|x| x.confidence >= SURE) {
        if !out.iter().any(|y| y.bounds.intersect(&x.bounds).area() > 0.8 * x.bounds.area()) {
            out.push(*x);
        }
    }
    // (what may be one around a screen, or a part of it, is that screen; a wall with a screen on it is no screen)
    for x in v.iter().filter(|x| x.confidence < SURE) {
        let same = |y: &Screen| {
            let common = y.bounds.intersect(&x.bounds).area();
            common > 0.8 * x.bounds.area() || y.confidence >= SURE && common > 0.8 * y.bounds.area() && common > 0.5 * x.bounds.area()
        };
        if !out.iter().any(same) {
            out.push(*x);
        }
    }
    out.sort_by(|a, b| b.bounds.area().total_cmp(&a.bounds.area()));
    Ok(out)
}

/// What a person may want covered: the screens and what may be one, and pages whose sides are not to be seen (one that fills the picture, reaches out of it or is held in a
/// hand), by what is written on them.
pub fn offered(p: &Picture) -> Result<Vec<Screen>> {
    let mut v = flats(p)?;
    for b in writing(p) {
        if !v.iter().any(|x| x.bounds.intersect(&b).area() > 0.5 * b.area()) {
            let (x, y) = (b.x + b.w, b.y + b.h);
            v.push(Screen { quad: [[b.x, b.y], [x, b.y], [x, y], [b.x, y]], bounds: b, confidence: SURE * 0.5 })
        }
    }
    Ok(v)
}
// ------------------------------------------------------------------ writing, whatever lies around it
/// Where a picture is written on, with or without sides around it: a page that fills the picture, that reaches out of it, that is held in a hand. Boxes (0..1).
pub fn writing(p: &Picture) -> Vec<Box2> {
    crate::writing::written_on(p).into_iter().map(|w| w.bounds).collect()
}
