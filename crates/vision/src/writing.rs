//! Where a picture is written on: pages, tables, chats and what else is read, whatever frames them, also where they fill the picture or their sides are outside of it or
//! behind something. Writing is many small marks on one even ground, all of them darker than it or all lighter, of about one height and of different widths, in rows.
//! Leaves, rocks and water have marks and no ground, windows and bricks marks of one width, a sign a few of them. A second look at fewer marks asks for bands of rows
//! that are parted into words, with nothing between them.
use crate::frames::Picture;
use crate::geom::Box2;

/// A part of a picture that is written on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Written {
    pub bounds: Box2,
    /// How many marks there are.
    pub marks: usize,
    /// How high they are, points of the picture.
    pub high: f32,
    pub rows: usize,
    /// How bright what they are written on is.
    pub ground: f32,
}
/// Marks (letters, words) and rows of them that make a page. A title, a subtitle, a sign and the name of a street have fewer.
const MARKS: usize = 16;
const ROWS: usize = 4;
/// How much of what hangs together lies in rows, times how much of it is of one height.
const ORDER: f32 = 0.3;
/// How far apart the marks of a row may lie, widths (photographed pages 2.5 and less, leaves and stones 3 and more).
const APART: f32 = 3.0;
/// The same, of what is small or of both kinds: letters of a line.
const CLOSE: f32 = 0.5;
/// The smallest letters, points: lights of a city at night are as many, and smaller. Smaller ones are read where they are close together.
const SMALL: f32 = 5.0;
/// Words where bands of lines are seen: so many, so much darker or lighter than their ground, so many times as wide as they are high. (A chat has few words, and a ground for
/// each bubble: drawn ones have 11 to 60 of them, 0.57 of full scale and more, 2.0 times; what else has bands 0.46 and less, or 1.2 times.)
const WORDS: usize = 11;
const INK: f32 = 0.4;
const WIDE: f32 = 1.8;
/// The smallest page, share of the picture.
const LEAST: f32 = 0.02;
/// Side of a tile, points.
const TILE: usize = 16;
/// One mark: its box in points.
#[derive(Copy, Clone, Debug)]
struct Mark {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    n: usize,
    dark: bool,
    ground: f32,
    /// How far it is from its ground.
    ink: f32,
}
impl Mark {
    fn w(&self) -> f32 {
        (self.x1 - self.x0 + 1) as f32
    }
    fn h(&self) -> f32 {
        (self.y1 - self.y0 + 1) as f32
    }
    fn mid(&self) -> [f32; 2] {
        [(self.x0 + self.x1) as f32 * 0.5, (self.y0 + self.y1) as f32 * 0.5]
    }
}
/// A picture of one number a point, 0..1.
struct Grey {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
impl Grey {
    /// Half of it.
    fn half(&self) -> Grey {
        let (w, h) = (self.w / 2, self.h / 2);
        let v = (0..w * h)
            .map(|k| {
                let (x, y) = (k % w * 2, k / w * 2);
                (self.v[y * self.w + x] + self.v[y * self.w + x + 1] + self.v[(y + 1) * self.w + x] + self.v[(y + 1) * self.w + x + 1])
                    * 0.25
            })
            .collect();
        Grey { w, h, v }
    }
}
/// The ground of every tile: the brightness that most of what is around it has (three by three tiles), and how much of that has it.
fn grounds(g: &Grey) -> (usize, usize, Vec<(f32, f32)>) {
    const BINS: usize = 64;
    let (tw, th) = (g.w.div_ceil(TILE), g.h.div_ceil(TILE));
    let mut hist = vec![[0u16; BINS]; tw * th];
    for (i, v) in g.v.iter().enumerate() {
        let (x, y) = (i % g.w, i / g.w);
        hist[y / TILE * tw + x / TILE][((v * BINS as f32) as usize).min(BINS - 1)] += 1
    }
    let out = (0..tw * th)
        .map(|k| {
            let (x, y) = (k % tw, k / tw);
            let mut sum = [0u32; BINS];
            for j in y.saturating_sub(1)..(y + 2).min(th) {
                for i in x.saturating_sub(1)..(x + 2).min(tw) {
                    (0..BINS).for_each(|b| sum[b] += hist[j * tw + i][b] as u32)
                }
            }
            let all: u32 = sum.iter().sum();
            // (a ground has a little noise: three steps)
            let at = |b: usize| sum[b.saturating_sub(1)..(b + 2).min(BINS)].iter().sum::<u32>();
            let best = (0..BINS).max_by_key(|b| (at(*b), sum[*b])).unwrap_or(0);
            ((best as f32 + 0.5) / BINS as f32, at(best) as f32 / all.max(1) as f32)
        })
        .collect();
    (tw, th, out)
}
/// Marks: what differs from the ground around it and hangs together, not larger than letters and words are.
fn marks(g: &Grey, tw: usize, ground: &[(f32, f32)]) -> Vec<Mark> {
    // darker (1) or lighter (2) than an even ground
    let sign: Vec<u8> =
        g.v.iter()
            .enumerate()
            .map(|(i, v)| {
                let (m, share) = ground[i / g.w / TILE * tw + i % g.w / TILE];
                let d = v - m;
                if share < 0.4 {
                    0
                } else if d < -0.1 {
                    1
                } else if d > 0.1 {
                    2
                } else {
                    0
                }
            })
            .collect();
    let ground_of = |i: usize| ground[i / g.w / TILE * tw + i % g.w / TILE].0;
    let mut seen = vec![false; sign.len()];
    let (mut out, mut todo) = (vec![], vec![]);
    for i in 0..sign.len() {
        if sign[i] == 0 || seen[i] {
            continue;
        }
        let s = sign[i];
        let mut m = Mark { x0: g.w, y0: g.h, x1: 0, y1: 0, n: 0, dark: s == 1, ground: ground_of(i), ink: 0.0 };
        todo.push(i);
        seen[i] = true;
        while let Some(p) = todo.pop() {
            let (x, y) = (p % g.w, p / g.w);
            m = Mark { x0: m.x0.min(x), y0: m.y0.min(y), x1: m.x1.max(x), y1: m.y1.max(y), n: m.n + 1, ..m };
            let own = ground_of(p);
            m.ink += (g.v[p] - own).abs();
            let mut go = |q: usize| {
                // (what lies on another ground is something else: a bubble is no part of the words on it)
                if sign[q] == s && !seen[q] && (ground_of(q) - own).abs() < 0.06 {
                    seen[q] = true;
                    todo.push(q)
                }
            };
            if x > 0 {
                go(p - 1)
            }
            if x + 1 < g.w {
                go(p + 1)
            }
            if y > 0 {
                go(p - g.w)
            }
            if y + 1 < g.h {
                go(p + g.w)
            }
        }
        let (w, h) = (m.w(), m.h());
        // (a word is at most some twelve times as wide as it is high; rules and frames are not letters)
        if (3.0..=48.0).contains(&h) && (2.0..=h * 14.0).contains(&w) && m.n as f32 >= 0.15 * w * h {
            m.ink /= m.n as f32;
            out.push(m)
        }
    }
    out
}
/// Pages of one size of letters.
fn pages(g: &Grey, marks: &[Mark]) -> Vec<Written> {
    let (tw, th) = (g.w.div_ceil(TILE), g.h.div_ceil(TILE));
    // marks by tile, and tiles that belong together: at most two tiles of even ground between them
    let mut of: Vec<Vec<usize>> = vec![vec![]; tw * th];
    for (k, m) in marks.iter().enumerate() {
        let c = m.mid();
        of[c[1] as usize / TILE * tw + c[0] as usize / TILE].push(k)
    }
    let mut seen = vec![false; tw * th];
    let mut out = vec![];
    for i in 0..tw * th {
        if of[i].is_empty() || seen[i] {
            continue;
        }
        let (mut todo, mut own) = (vec![i], vec![]);
        seen[i] = true;
        while let Some(p) = todo.pop() {
            own.extend(of[p].iter().copied());
            let (x, y) = (p % tw, p / tw);
            for j in y.saturating_sub(3)..(y + 4).min(th) {
                for k in x.saturating_sub(3)..(x + 4).min(tw) {
                    let q = j * tw + k;
                    if !seen[q] && !of[q].is_empty() {
                        seen[q] = true;
                        todo.push(q)
                    }
                }
            }
        }
        out.extend(page(g, marks, &own))
    }
    out
}
fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}
/// Rows of marks: how many, which are in them, by how much the widths of neighbours differ, and how many widths are between them.
struct Rows {
    rows: usize,
    linked: Vec<Mark>,
    widths: f32,
    apart: f32,
}
/// Rows of marks that are written this way (0: level).
fn rows_of(like: &[Mark], high: f32, way: f32) -> Rows {
    let (sin, cos) = way.sin_cos();
    let along = |m: &Mark| m.mid()[0] * cos + m.mid()[1] * sin;
    let below = |m: &Mark| m.mid()[1] * cos - m.mid()[0] * sin;
    let (mut rows, mut linked, mut widths, mut apart) = (0, vec![], vec![], vec![]);
    let mut sorted = like.to_vec();
    sorted.sort_by(|a, b| below(a).total_cmp(&below(b)));
    let mut used = vec![false; sorted.len()];
    for i in 0..sorted.len() {
        if used[i] {
            continue;
        }
        let y = below(&sorted[i]);
        let row: Vec<usize> = (i..sorted.len()).take_while(|j| below(&sorted[*j]) - y <= 0.7 * high).filter(|j| !used[*j]).collect();
        row.iter().for_each(|j| used[*j] = true);
        let mut r: Vec<Mark> = row.iter().map(|j| sorted[*j]).collect();
        r.sort_by(|a, b| along(a).total_cmp(&along(b)));
        let gap = |a: &Mark, b: &Mark| along(b) - along(a) - 0.5 * (a.w() + b.w());
        apart.extend(r.windows(2).map(|w| gap(&w[0], &w[1]) / (0.5 * (w[0].w() + w[1].w()))));
        // beside each other: not farther than a few heights
        let near: Vec<(Mark, Mark)> = r.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| gap(a, b) < 4.0 * high).collect();
        if near.len() >= 2 {
            rows += 1;
            linked.push(near[0].0);
            linked.extend(near.iter().map(|n| n.1))
        }
        widths.extend(near.iter().map(|(a, b)| (a.w() - b.w()).abs() / a.w().max(b.w())))
    }
    Rows { rows, linked, widths: median(widths), apart: median(apart) }
}
/// Which way marks are written: to the nearest one on the right, if most of them agree about it (things that lie anyhow lie in every direction).
fn way_of(like: &[Mark], high: f32) -> Option<f32> {
    let next = |a: &Mark| {
        let to = like.iter().map(|b| [b.mid()[0] - a.mid()[0], b.mid()[1] - a.mid()[1]]).filter(|d| d[0] > 0.0 && d[1].abs() <= d[0]);
        to.map(|d| (d[0].hypot(d[1]), d[1].atan2(d[0]))).min_by(|x, y| x.0.total_cmp(&y.0)).filter(|x| x.0 < 12.0 * high)
    };
    let v: Vec<f32> = like.iter().filter_map(next).map(|x| x.1).collect();
    let m = median(v.clone());
    (m.abs() > 0.06 && v.iter().filter(|w| (*w - m).abs() < 0.12).count() * 5 >= v.len() * 2).then_some(m)
}
/// Whether marks that lie near each other are writing.
fn page(g: &Grey, all: &[Mark], own: &[usize]) -> Option<Written> {
    if own.len() < MARKS {
        return None;
    }
    let m: Vec<Mark> = own.iter().map(|k| all[*k]).collect();
    let high = median(m.iter().map(|m| m.h()).collect());
    // of about one height: letters with and without strokes above, small and large ones
    let like: Vec<Mark> = m.iter().copied().filter(|x| (0.5..2.0).contains(&(x.h() / high))).collect();
    if like.len() < MARKS || (like.len() as f32) < 0.6 * m.len() as f32 {
        return None;
    }
    // darker or lighter, not both. (Where both are, as in a table with a dark head: each alone, and closer together)
    let dark = like.iter().filter(|m| m.dark).count() as f32 / like.len() as f32;
    if (0.15..0.85).contains(&dark) {
        let part = |d: bool| of_one(g, like.iter().copied().filter(|m| m.dark == d).collect(), high, CLOSE);
        return [part(true), part(false)].into_iter().flatten().max_by(|a, b| a.bounds.area().total_cmp(&b.bounds.area()));
    }
    of_one(g, like, high, APART)
}
/// Whether marks of one height, darker than their ground or lighter, are writing.
fn of_one(g: &Grey, like: Vec<Mark>, high: f32, apart: f32) -> Option<Written> {
    let dark = like.iter().filter(|m| m.dark).count() as f32 / like.len().max(1) as f32;
    // stones, berries and dots as wide as they are high
    let square = like.iter().filter(|m| (0.75..1.35).contains(&(m.w() / m.h()))).count();
    if square as f32 > 0.85 * like.len() as f32 {
        return None;
    }
    // in order: in rows, of one height. Words and letters are of different widths, windows and bricks are not. (What is not level has to be it more)
    let even = like.iter().filter(|x| (0.7..1.4).contains(&(x.h() / high))).count() as f32 / like.len() as f32;
    let ordered = |way: f32, least: f32| {
        let r = rows_of(&like, high, way);
        let order = r.linked.len() as f32 / like.len() as f32 * even;
        (r.rows >= ROWS
            && r.linked.len() * 4 >= MARKS * 3
            && order >= least
            && r.widths >= 0.12
            && r.apart < apart
            && (high >= SMALL || r.apart < CLOSE))
            .then_some(r)
    };
    let Rows { rows, mut linked, .. } = ordered(0.0, ORDER).or_else(|| ordered(way_of(&like, high)?, 1.5 * ORDER))?;
    // on one ground, or on some that are like it (bubbles): what lies beside the page on a wall is none of it. With what stands alone in its row a few heights away
    let ground = median(linked.iter().map(|m| m.ground).collect());
    let on = |m: &Mark| (m.ground - ground).abs() < (0.2 * ground).max(0.12);
    linked.retain(on);
    let boxed = |v: &[Mark]| {
        v.iter().fold([f32::MAX, f32::MAX, 0.0, 0.0], |b: [f32; 4], m| {
            [b[0].min(m.x0 as f32), b[1].min(m.y0 as f32), b[2].max(m.x1 as f32 + 1.0), b[3].max(m.y1 as f32 + 1.0)]
        })
    };
    let (b, far) = (boxed(&linked), 3.0 * high);
    let near = |m: &Mark| {
        let c = m.mid();
        on(m) && c[0] > b[0] - far && c[0] < b[2] + far && c[1] > b[1] - far && c[1] < b[3] + far
    };
    linked.extend(like.iter().copied().filter(near));
    let b = boxed(&linked);
    let (w, h) = (g.w as f32, g.h as f32);
    let bounds = Box2::new(b[0] / w, b[1] / h, (b[2] - b[0]) / w, (b[3] - b[1]) / h);
    (bounds.area() >= LEAST).then_some(Written { bounds, marks: like.len(), high, rows, ground })
}
/// Words in a part of a picture: of one height, darker or lighter, not both, by as much, wider than high.
fn words(g: &Grey, marks: &[Mark], part: &Box2) -> Option<Written> {
    let m: Vec<&Mark> = marks
        .iter()
        .filter(|m| {
            let c = m.mid();
            part.contains([c[0] / g.w as f32, c[1] / g.h as f32])
        })
        .collect();
    let high = median(m.iter().map(|m| m.h()).collect());
    let like: Vec<&Mark> = m.into_iter().filter(|x| (0.5..2.0).contains(&(x.h() / high))).collect();
    if like.len() < WORDS {
        return None;
    }
    let of = |f: &dyn Fn(&Mark) -> f32| median(like.iter().map(|m| f(m)).collect());
    let (dark, ink) = (like.iter().filter(|m| m.dark).count() as f32 / like.len() as f32, of(&|m| m.ink));
    let is = !(0.2..0.8).contains(&dark) && ink >= INK && of(&|m| m.w() / m.h()) >= WIDE;
    is.then(|| Written { bounds: *part, marks: like.len(), high, rows: 0, ground: of(&|m| m.ground) })
}
/// The parts of a picture that are written on, the largest first.
pub fn written_on(p: &Picture) -> Vec<Written> {
    let v =
        p.bgra.as_chunks::<4>().0.iter().map(|c| (0.2126 * c[2] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[0] as f32) / 255.0).collect();
    // the picture, a half and a quarter of it, each with its marks
    let mut levels: Vec<(Grey, Vec<Mark>)> = vec![];
    let mut g = Grey { w: p.w as usize, h: p.h as usize, v };
    while levels.len() < 3 && g.w >= 64 && g.h >= 64 {
        let (tw, _, ground) = grounds(&g);
        let m = marks(&g, tw, &ground);
        let half = g.half();
        levels.push((std::mem::replace(&mut g, half), m))
    }
    let mut all: Vec<Written> = levels
        .iter()
        .enumerate()
        .flat_map(|(k, (g, m))| pages(g, m).into_iter().map(move |w| Written { high: w.high * (1 << k) as f32, ..w }))
        .collect();
    all.sort_by(|a, b| b.bounds.area().total_cmp(&a.bounds.area()));
    let mut out: Vec<Written> = vec![];
    for x in all {
        // the same page at another size, and a part of one
        if !out.iter().any(|y| y.bounds.intersect(&x.bounds).area() > 0.6 * x.bounds.area()) {
            out.push(x)
        }
    }
    // where no page is: bands of lines, if there are words at all
    let some = |m: &[Mark]| m.iter().filter(|m| m.ink >= INK && m.w() >= m.h()).count() >= WORDS;
    if out.is_empty() && levels.iter().any(|l| some(&l.1)) {
        for b in bands(&levels[0].0) {
            out.extend(
                levels.iter().enumerate().find_map(|(k, (g, m))| words(g, m, &b).map(|w| Written { high: w.high * (1 << k) as f32, ..w })),
            )
        }
    }
    out.sort_by(|a, b| b.bounds.area().total_cmp(&a.bounds.area()));
    out
}
/// Where lines of writing are seen by their bands: boxes (0..1); what is nearer than a window to another is one of them.
fn bands(l: &Grey) -> Vec<Box2> {
    // half as large: strokes are still there, noise is less
    let k = (l.w / 640).max(1);
    let (w, h) = (l.w / k, l.h / k);
    if w < 80 || h < 80 {
        return vec![];
    }
    let mut v = vec![0.0f32; w * h];
    for (i, o) in v.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let sum: f32 = (0..k * k).map(|j| l.v[(y * k + j / k) * l.w + x * k + j % k]).sum();
        *o = sum / (k * k) as f32
    }
    // a quarter of its width, a third of its height: three lines at least
    let (ww, wh) = (w / 4, h / 3);
    let mut found: Vec<[usize; 4]> = vec![];
    for y in (0..=h - wh).step_by((wh / 4).max(1)) {
        for x in (0..=w - ww).step_by((ww / 2).max(1)) {
            if lines(&v, w, [x, y, ww, wh]) {
                found.push([x, y, x + ww, y + wh])
            }
        }
    }
    // (windows that touch are one; one alone is something else)
    let mut out: Vec<([usize; 4], usize)> = vec![];
    for f in found {
        let mut one = (f, 1);
        out.retain(|o| {
            let apart = o.0[2] < one.0[0] || one.0[2] < o.0[0] || o.0[3] < one.0[1] || one.0[3] < o.0[1];
            if !apart {
                one.0 = [one.0[0].min(o.0[0]), one.0[1].min(o.0[1]), one.0[2].max(o.0[2]), one.0[3].max(o.0[3])];
                one.1 += o.1
            }
            apart
        });
        out.push(one)
    }
    let of = |v: usize, all: usize| v as f32 / all as f32;
    out.into_iter().filter(|o| o.1 >= 2).map(|(b, _)| Box2::new(of(b[0], w), of(b[1], h), of(b[2] - b[0], w), of(b[3] - b[1], h))).collect()
}
/// Lines of writing in a window: an even ground, strokes that are all darker or all lighter than it, in bands with nothing between them, and in each band parted
/// into words. Branches and leaves have no bands, blinds and shelves no words, pictures no ground.
fn lines(v: &[f32], w: usize, [x0, y0, ww, wh]: [usize; 4]) -> bool {
    let at = |x: usize, y: usize| v[(y0 + y) * w + x0 + x];
    // the ground: the brightness that most of it has, to a few hundredths
    let mut hist = [0u32; 64];
    (0..ww * wh).for_each(|i| hist[((at(i % ww, i / ww) * 63.0) as usize).min(63)] += 1);
    let near = |k: usize| (k.saturating_sub(2)..=(k + 2).min(63)).map(|j| hist[j]).sum::<u32>();
    let top = (0..64).max_by_key(|k| (near(*k), hist[*k])).unwrap_or(0);
    let all = (ww * wh) as f32;
    if (near(top) as f32) < 0.45 * all {
        return false;
    }
    let ground = (top as f32 + 0.5) / 64.0;
    let (mut dark, mut light) = (0u32, 0u32);
    for i in 0..ww * wh {
        let d = at(i % ww, i / ww) - ground;
        dark += (d < -0.12) as u32;
        light += (d > 0.12) as u32
    }
    let (ink, other) = (dark.max(light), dark.min(light));
    if (ink as f32) < 0.03 * all || ink as f32 > 0.45 * all || other as f32 > 0.2 * ink as f32 {
        return false;
    }
    let darker = dark > light;
    let is = |x: usize, y: usize| {
        let d = at(x, y) - ground;
        if darker { d < -0.12 } else { d > 0.12 }
    };
    // of all directions that lines may have (shear: so many rows over the width) the one in which rows differ most: how much ink each has, and in how many pieces
    let mut rows: Option<(f32, Vec<(u32, u32)>)> = None;
    for shear in -8..=8 {
        let slope = shear as f32 / 8.0 * 0.55;
        // (rows of the middle, as far as all of one lies in the window)
        let off = |x: usize| ((x as f32 - ww as f32 * 0.5) * slope).round() as i32;
        let reach = (ww as f32 * 0.5 * slope.abs()).ceil() as i32;
        let all: Vec<i32> = (reach..wh as i32 - reach).collect();
        if all.len() < wh / 2 {
            continue;
        }
        let of = |y: i32| (0..ww).map(|x| is(x, (y + off(x)) as usize)).collect::<Vec<bool>>();
        let count: Vec<(u32, u32)> = all
            .iter()
            .map(|y| {
                let r = of(*y);
                (r.iter().filter(|b| **b).count() as u32, r.windows(2).filter(|p| !p[0] && p[1]).count() as u32 + r[0] as u32)
            })
            .collect();
        let mean = count.iter().map(|c| c.0 as f32).sum::<f32>() / count.len() as f32;
        let spread = count.iter().map(|c| (c.0 as f32 - mean).powi(2)).sum::<f32>() / count.len() as f32;
        if rows.as_ref().is_none_or(|r| spread > r.0) {
            rows = Some((spread, count))
        }
    }
    let Some((_, count)) = rows else { return false };
    let mut full: Vec<u32> = count.iter().map(|c| c.0).collect();
    full.sort();
    let most = full[full.len() * 9 / 10] as f32;
    if most < 0.12 * ww as f32 {
        return false;
    }
    // bands of rows that have ink, gaps of rows that have next to none
    let (mut bands, mut gaps, mut words, mut begin, mut k) = (0, 0usize, vec![], vec![], 0);
    while k < count.len() {
        let inked = count[k].0 as f32 > 0.25 * most;
        let mut j = k;
        while j < count.len() && (count[j].0 as f32 > 0.25 * most) == inked {
            j += 1
        }
        if inked && j - k >= 2 {
            bands += 1;
            if k > 0 {
                begin.push(k as f32)
            }
            words.push(count[k..j].iter().map(|c| c.1).max().unwrap_or(0))
        }
        if !inked {
            gaps += count[k..j].iter().filter(|c| (c.0 as f32) < 0.1 * most).count()
        }
        k = j
    }
    words.sort();
    // three lines or more, as far from each other (but for one that is left out; in a table every second one, with the rules between them), a fifth of the height
    // between them, two pieces or more in the middle one
    let even = |far: usize| {
        let steps: Vec<f32> = begin.windows(far + 1).map(|w| w[far] - w[0]).collect();
        let (lo, hi) = steps.iter().fold((f32::MAX, 0.0f32), |m, s| (m.0.min(*s), m.1.max(*s)));
        steps.len() > far && hi <= if far == 1 { 2.2 } else { 1.25 } * lo
    };
    bands >= 3 && (even(1) || even(2)) && gaps as f32 >= 0.2 * count.len() as f32 && words[words.len() / 2] >= 2
}
