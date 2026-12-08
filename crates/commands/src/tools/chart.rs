//! `grade op=chart` (color-chart): a colour chart in the picture, where it is and which way up, and the matrix that makes its patches what they are; for what a display
//! shows a small table of its codes on top of that.
use super::view::exact;
use super::*;
use pn_color::chart::{self, Chart};
use pn_color::chart_shown::{self, GAMUT, Shown, Table};
use pn_color::Mat3;
use pn_media::Image as Img;
use pn_model::edit as ed;
use pn_render::RenderOpts;

/// The node of the chart, known by its label: the next solution takes its place.
pub(crate) const LABEL: &str = "Color chart";
/// The space of the numbers that the matrix works on: light.
const SPACE: &str = "linear-rec2020";
type P = [f64; 2];

/// Mean light of the middle of every patch, and how many of its pixels are clipped or no number.
fn patches(img: &Img, h: &[f64; 9], cols: usize, rows: usize) -> Vec<[f64; 3]> {
    const N: usize = 9;
    let mut out = vec![];
    for r in 0..rows {
        for c in 0..cols {
            let (mut v, mut n) = ([0.0; 3], 0.0);
            for j in 0..N {
                for i in 0..N {
                    // the middle two fifths of it
                    let at = |k: usize, of: usize| of as f64 + 0.3 + 0.4 * (k as f64 + 0.5) / N as f64;
                    let p = chart::through(h, [at(i, c) / cols as f64, at(j, r) / rows as f64]);
                    let (x, y) = ((p[0] * img.w as f64) as i64, (p[1] * img.h as f64) as i64);
                    if x < 0 || y < 0 || x >= img.w as i64 || y >= img.h as i64 {
                        continue;
                    }
                    let q = img.px[y as usize * img.w as usize + x as usize];
                    (0..3).for_each(|k| v[k] += q[k] as f64);
                    n += 1.0
                }
            }
            out.push(if n >= (N * N / 2) as f64 { v.map(|x| x / n) } else { [f64::NAN; 3] })
        }
    }
    out
}
fn de(a: [f64; 3], b: [f64; 3]) -> f64 {
    crate::difference::de2000(a, b)
}
/// What a chart at a place comes to: the matrix, and how far every patch is from what it is, before and after.
struct Solved {
    m: Mat3,
    before: f64,
    mean: f64,
    max: f64,
    each: Vec<f64>,
}
fn solved(seen: &[[f64; 3]], want: &[[f64; 3]], of: &Chart) -> Option<Solved> {
    let m = chart::solve(seen, want, |k| of.neutral(k))?;
    let lab = |c: [f64; 3]| chart::lab(GAMUT, pn_color::D65, c);
    let each: Vec<f64> = seen.iter().zip(want).map(|(s, w)| de(lab(m.apply(*s)), lab(*w))).collect();
    // before: with the light of the picture as bright as it should be
    let g = |v: &[[f64; 3]]| v.iter().filter(|c| c[1].is_finite()).map(|c| c[1]).sum::<f64>();
    let k = g(want) / g(seen).max(1e-9);
    let before = seen.iter().zip(want).map(|(s, w)| de(lab(s.map(|x| x * k)), lab(*w))).sum::<f64>() / seen.len() as f64;
    let mean = each.iter().sum::<f64>() / each.len() as f64;
    Some(Solved { m, before, mean, max: each.iter().copied().fold(0.0, f64::max), each })
}
/// How many patches of a table are enough: what is nearer than that is not told from it.
const ENOUGH: f64 = 0.5;
/// What the chart comes to on a display: the matrix that its rendering shows nearest, and the table of codes on top of it.
fn on_display(s: &Shown, seen: &[[f64; 3]], from: &Solved, of: &Chart, table: bool) -> (Solved, Table) {
    let m = s.nearer(seen, &from.m, |k| of.neutral(k));
    let with = |m: Mat3| {
        let t = if table { s.table(seen, &m, ENOUGH, de) } else { Table::default() };
        let each: Vec<f64> = (0..seen.len()).map(|k| de(s.of(&m, (!t.points.is_empty()).then_some(&t), seen[k]), s.patch(k))).collect();
        (m, t, each)
    };
    let worst = |x: &(Mat3, Table, Vec<f64>)| x.2.iter().copied().fold(0.0, f64::max);
    let near = with(m);
    // (where a curve has been over the picture, from its white on)
    let other = s.to_white(seen, &near.0, |k| of.neutral(k)).filter(|_| table && worst(&near) > 1.0).map(with).filter(|o| worst(o) < 0.8 * worst(&near));
    let (m, t, each) = other.unwrap_or(near);
    // before: with the light of the picture as bright as it should be
    let g = from.m.row(1).iter().sum::<f64>().abs();
    let before = (0..seen.len()).map(|k| de(s.of(&Mat3::diag(g, g, g), None, seen[k]), s.patch(k))).sum::<f64>() / seen.len() as f64;
    let mean = each.iter().sum::<f64>() / each.len() as f64;
    (Solved { m, before, mean, max: each.iter().copied().fold(0.0, f64::max), each }, t)
}
// ------------------------------------------------------------------ where it is
/// An even part of the picture: where its middle is, how large it is.
#[derive(Copy, Clone, Debug)]
struct Blob {
    at: P,
    area: f64,
}
/// Even parts that may be patches.
fn blobs(img: &Img) -> Vec<Blob> {
    let (w, h) = (img.w as usize, img.h as usize);
    let code: Vec<[f32; 3]> = img.px.iter().map(|p| [0, 1, 2].map(|k| p[k].max(0.0).powf(1.0 / 2.4))).collect();
    let apart = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
    // as even as the noise of the picture lets it be: three times the middle difference of neighbours
    let mut d: Vec<f32> = (0..h).step_by(3).flat_map(|y| (0..w - 1).step_by(3).map(move |x| (x, y))).map(|(x, y)| apart(code[y * w + x], code[y * w + x + 1])).collect();
    d.sort_by(f32::total_cmp);
    let edge = (3.0 * d[d.len() / 2]).clamp(0.012, 0.05);
    let flat: Vec<bool> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            x > 0 && y > 0 && x + 1 < w && y + 1 < h && [i - 1, i + 1, i - w, i + w].iter().all(|j| apart(code[i], code[*j]) < edge)
        })
        .collect();
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    for i in 0..w * h {
        if !flat[i] || seen[i] {
            continue;
        }
        let (mut todo, mut n, mut sum, mut lo, mut hi) = (vec![i], 0usize, [0usize; 2], [w, h], [0usize; 2]);
        seen[i] = true;
        let mut mean = [0f64; 3];
        while let Some(p) = todo.pop() {
            let (x, y) = (p % w, p / w);
            n += 1;
            (0..3).for_each(|k| mean[k] += (code[p][k] as f64 - mean[k]) / n as f64);
            (sum[0], sum[1]) = (sum[0] + x, sum[1] + y);
            (lo, hi) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]);
            for q in [p - 1, p + 1, p - w, p + w] {
                if flat[q] && !seen[q] && (0..3).all(|k| (code[q][k] as f64 - mean[k]).abs() < 0.06) {
                    seen[q] = true;
                    todo.push(q)
                }
            }
        }
        let size = [(hi[0] - lo[0] + 1) as f64, (hi[1] - lo[1] + 1) as f64];
        let (area, all) = (n as f64, (w * h) as f64);
        let full = area / (size[0] * size[1]);
        if area > 24.0 && area > all * 1e-4 && area < all * 0.04 && full > 0.45 && (0.35..2.9).contains(&(size[0] / size[1])) {
            out.push(Blob { at: [sum[0] as f64 / area, sum[1] as f64 / area], area })
        }
    }
    out.sort_by(|a, b| b.area.total_cmp(&a.area));
    out.truncate(1200);
    out
}
/// Even parts by where they lie.
struct Near<'a> {
    b: &'a [Blob],
    cells: std::collections::HashMap<(i32, i32), Vec<usize>>,
}
impl<'a> Near<'a> {
    const CELL: f64 = 24.0;
    fn of(b: &'a [Blob]) -> Near<'a> {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
        b.iter().enumerate().for_each(|(k, x)| cells.entry(Self::cell(x.at)).or_default().push(k));
        Near { b, cells }
    }
    fn cell(p: P) -> (i32, i32) {
        ((p[0] / Self::CELL).floor() as i32, (p[1] / Self::CELL).floor() as i32)
    }
    /// Those whose middle is not farther than this, and how far.
    fn within(&self, p: P, r: f64) -> impl Iterator<Item = (f64, usize)> + '_ {
        let ((x0, y0), (x1, y1)) = (Self::cell([p[0] - r, p[1] - r]), Self::cell([p[0] + r, p[1] + r]));
        let all = (y0..=y1).flat_map(move |y| (x0..=x1).filter_map(move |x| self.cells.get(&(x, y)))).flatten();
        all.map(move |k| ((self.b[*k].at[0] - p[0]).hypot(self.b[*k].at[1] - p[1]), *k)).filter(move |x| x.0 < r)
    }
    /// About as large as another one.
    fn alike(&self, a: usize, c: usize) -> bool {
        a != c && (0.3..3.3).contains(&(self.b[c].area / self.b[a].area))
    }
    /// Where a lattice may begin: at what has the most around it that is as large as itself, a patch from it. (Not at what is largest: a wall has larger even parts than a chart in front of it.)
    fn begins(&self) -> Vec<usize> {
        let many = |s: usize| self.within(self.b[s].at, 2.4 * self.b[s].area.sqrt()).filter(|x| self.alike(s, x.1)).count().min(8);
        let mut v: Vec<(usize, usize)> = (0..self.b.len()).map(|s| (many(s), s)).filter(|x| x.0 >= 2).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.into_iter().map(|x| x.1).collect()
    }
}
/// Even parts as a lattice, from one of them on: which place of it each is. The steps follow the perspective.
fn lattice(near: &Near, from: usize, u: P, v: P, most: i32) -> std::collections::HashMap<(i32, i32), usize> {
    let b = near.b;
    let mut at: std::collections::HashMap<(i32, i32), usize> = [((0, 0), from)].into();
    let mut step: std::collections::HashMap<(i32, i32), (P, P)> = [((0, 0), (u, v))].into();
    let mut todo = std::collections::VecDeque::from([(0, 0)]);
    let mut used = std::collections::HashSet::from([from]);
    while let Some(c) = todo.pop_front() {
        let (here, (u, v)) = (b[at[&c]].at, step[&c]);
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (c.0 + di, c.1 + dj);
            if at.contains_key(&n) || n.0.abs() > most || n.1.abs() > most {
                continue;
            }
            let s = if di != 0 { [u[0] * di as f64, u[1] * di as f64] } else { [v[0] * dj as f64, v[1] * dj as f64] };
            let want = [here[0] + s[0], here[1] + s[1]];
            let len = s[0].hypot(s[1]);
            let Some((_, k)) = near.within(want, 0.28 * len).filter(|x| !used.contains(&x.1)).min_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
            if !near.alike(at[&c], k) {
                continue;
            }
            let moved = [b[k].at[0] - here[0], b[k].at[1] - here[1]];
            let mix = |a: P, m: P, g: f64| [a[0] + (m[0] * g - a[0]) * 0.5, a[1] + (m[1] * g - a[1]) * 0.5];
            let steps = if di != 0 { (mix(u, moved, di as f64), v) } else { (u, mix(v, moved, dj as f64)) };
            at.insert(n, k);
            step.insert(n, steps);
            used.insert(k);
            todo.push_back(n);
        }
    }
    at
}
/// The map of the plane (0 to 1 over the patches) that a part of a lattice fits best: least squares, as many places as there are.
fn fitted(pairs: &[(P, P)]) -> Option<[f64; 9]> {
    // eight unknowns: rows u v 1 0 0 0 -ux -vx = x and 0 0 0 u v 1 -uy -vy = y
    let mut a = [[0.0f64; 9]; 8];
    for ([u, v], [x, y]) in pairs {
        for (row, t) in [([*u, *v, 1.0, 0.0, 0.0, 0.0, -u * x, -v * x], *x), ([0.0, 0.0, 0.0, *u, *v, 1.0, -u * y, -v * y], *y)] {
            for i in 0..8 {
                (0..8).for_each(|j| a[i][j] += row[i] * row[j]);
                a[i][8] += row[i] * t
            }
        }
    }
    for i in 0..8 {
        let p = (i..8).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-10 {
            return None;
        }
        for k in 0..8 {
            if k != i {
                let f = a[k][i] / a[i][i];
                for j in i..9 {
                    a[k][j] -= f * a[i][j]
                }
            }
        }
    }
    let s: [f64; 8] = std::array::from_fn(|i| a[i][8] / a[i][i]);
    Some([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], 1.0])
}
/// The corners of a chart that was found, by the even parts that lie where its patches do: what stood beside it and was taken for one of them is left out.
fn settled(place: &Near, img: &Img, of: &Chart, mut q: [P; 4]) -> Option<[P; 4]> {
    let (cols, rows, size) = (of.cols, of.rows(), [img.w as f64, img.h as f64]);
    for _ in 0..4 {
        let h = chart::homography(q)?;
        let at = |c: f64, r: f64| { let p = chart::through(&h, [c / cols as f64, r / rows as f64]); [p[0] * size[0], p[1] * size[1]] };
        let mut pairs: Vec<(P, P)> = vec![];
        for (c, r) in (0..rows).flat_map(|r| (0..cols).map(move |c| (c as f64 + 0.5, r as f64 + 0.5))) {
            let (p, x, y) = (at(c, r), at(c + 1.0, r), at(c, r + 1.0));
            let step = (x[0] - p[0]).hypot(x[1] - p[1]).min((y[0] - p[0]).hypot(y[1] - p[1]));
            let Some((_, k)) = place.within(p, 0.2 * step).min_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
            pairs.push(([c / cols as f64, r / rows as f64], [place.b[k].at[0] / size[0], place.b[k].at[1] / size[1]]))
        }
        if pairs.len() < cols * rows * 2 / 3 {
            return None;
        }
        let m = fitted(&pairs)?;
        q = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|p| chart::through(&m, p));
    }
    Some(q)
}
/// The corners of the patches of a chart in the picture (0 to 1; top left of the chart first, then round as a clock), and how well it fits.
fn find(img: &Img, b: &[Blob], of: &Chart, want: &[[f64; 3]]) -> Option<([P; 4], f64)> {
    let (cols, rows) = (of.cols as i32, of.rows() as i32);
    let mut best: Option<([P; 4], f64)> = None;
    let mut tried: std::collections::HashSet<Vec<usize>> = Default::default();
    let place = Near::of(b);
    // (how often each was in a lattice that was looked at: what begins there is that one again)
    let mut had = vec![0u32; b.len()];
    let mut begun = 0;
    for s in place.begins() {
        if had[s] >= 25 {
            continue;
        }
        begun += 1;
        if begun > 500 {
            break;
        }
        // its neighbours: two steps that lead to others, about square
        let mut near: Vec<(f64, usize)> = place.within(b[s].at, 8.0 * b[s].area.sqrt()).filter(|x| place.alike(s, x.1)).collect();
        near.sort_by(|x, y| x.0.total_cmp(&y.0));
        near.truncate(5);
        for (i, (la, a)) in near.iter().enumerate() {
            for (lb, c) in &near[i + 1..] {
                let (u, v) = ([b[*a].at[0] - b[s].at[0], b[*a].at[1] - b[s].at[1]], [b[*c].at[0] - b[s].at[0], b[*c].at[1] - b[s].at[1]]);
                let cross = u[0] * v[1] - u[1] * v[0];
                if cross.abs() < 0.6 * la * lb || !(0.45..2.2).contains(&(la / lb)) {
                    continue;
                }
                // (not mirrored: from the one to the other as a clock goes)
                let (u, v) = if cross > 0.0 { (u, v) } else { (v, u) };
                let l = lattice(&place, s, u, v, cols.max(rows));
                let mut key: Vec<usize> = l.values().copied().collect();
                key.sort();
                if (l.len() as i32) < cols * rows * 2 / 3 {
                    continue;
                }
                key.iter().for_each(|k| had[*k] += 1);
                if !tried.insert(key) {
                    continue;
                }
                for (w, h, turned) in [(cols, rows, false), (rows, cols, true)] {
                    let (x0, x1) = (l.keys().map(|k| k.0).min()?, l.keys().map(|k| k.0).max()?);
                    let (y0, y1) = (l.keys().map(|k| k.1).min()?, l.keys().map(|k| k.1).max()?);
                    // a side of it may be the dark edge of the board, so the chart may lie one further than what was found
                    for oy in y0 - 1..=y1 - h + 2 {
                        for ox in x0 - 1..=x1 - w + 2 {
                            let pairs: Vec<(P, P)> = l
                                .iter()
                                .filter(|(k, _)| k.0 >= ox && k.0 < ox + w && k.1 >= oy && k.1 < oy + h)
                                .map(|(k, i)| ([((k.0 - ox) as f64 + 0.5) / w as f64, ((k.1 - oy) as f64 + 0.5) / h as f64], [b[*i].at[0] / img.w as f64, b[*i].at[1] / img.h as f64]))
                                .collect();
                            if (pairs.len() as i32) < w * h * 2 / 3 {
                                continue;
                            }
                            let Some(m) = fitted(&pairs) else { continue };
                            let q = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|p| chart::through(&m, p));
                            // which of its corners is the first of the chart
                            for turn in [turned as usize, turned as usize + 2] {
                                let q: [P; 4] = std::array::from_fn(|k| q[(k + turn) % 4]);
                                let Some(hm) = chart::homography(q) else { continue };
                                let got = patches(img, &hm, of.cols, of.rows());
                                let Some(x) = solved(&got, want, of) else { continue };
                                if best.as_ref().is_none_or(|b| x.mean < b.1) {
                                    best = Some((q, x.mean))
                                }
                            }
                        }
                    }
                }
            }
        }
        if best.as_ref().is_some_and(|b| b.1 < 1.5) {
            break;
        }
    }
    let nearer = best.as_ref().and_then(|b| {
        let q = settled(&place, img, of, b.0)?;
        let x = solved(&patches(img, &chart::homography(q)?, of.cols, of.rows()), want, of)?;
        (x.mean <= b.1).then_some((q, x.mean))
    });
    let best = nearer.or(best);
    // a lattice of something else does not come to the colours of a chart
    best.filter(|b| b.1 < 8.0)
}
/// Which of the charts that are known lies there, where nobody says it: the one with the most patches (the ColorChecker SG has those of the Classic in its middle); of its editions the one
/// that comes nearer.
fn which(img: &Img, b: &[Blob], white: (f64, f64)) -> Option<(Chart, [P; 4])> {
    let of = |id: &str| Chart::named(id).map(|c| (c.light(GAMUT, white), c));
    let (want, c) = of("colorchecker_sg")?;
    let (quad, _) = find(img, b, &c, &want)?;
    let seen = patches(img, &chart::homography(quad)?, c.cols, c.rows());
    let (before, old) = of("colorchecker_sg_2005")?;
    let mean = |w: &[[f64; 3]], c: &Chart| solved(&seen, w, c).map_or(f64::INFINITY, |x| x.mean);
    let newer = mean(&want, &c) <= mean(&before, &old);
    Some((if newer { c } else { old }, quad))
}
// ------------------------------------------------------------------ the command
fn chart_of(a: &Args) -> Result<Chart> {
    let custom = a.list("patches");
    let Some(id) = a.str("chart") else {
        return Ok(Chart::named("colorchecker").unwrap());
    };
    if id != "custom" {
        ensure!(custom.is_empty(), "patches are those of chart=custom");
        return Chart::named(id).with_context(|| format!("chart: {}, or custom with patches and columns, not '{id}'", chart::CHARTS.join(", ")));
    }
    let cols = a.i64("columns").context("chart=custom needs columns: how many patches there are in a row")? as usize;
    let lab: Vec<[f64; 3]> = custom
        .iter()
        .enumerate()
        .map(|(i, v)| v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok().with_context(|| format!("patches[{i}]: [L, a, b] (D50), row by row, not {v}")))
        .collect::<Result<_>>()?;
    ensure!((6..=400).contains(&lab.len()) && (2..=40).contains(&cols) && lab.len() % cols == 0, "chart=custom: 6 to 400 patches in whole rows of 2 to 40 columns, not {} in {cols}", lab.len());
    Ok(Chart { id: "custom".into(), cols, lab })
}
fn white_of(a: &Args) -> Result<(f64, f64)> {
    Ok(match a.str("white") {
        None | Some("d65") => pn_color::D65,
        Some("d60") => pn_color::D60,
        Some("d50") => (0.3457, 0.3585),
        Some("dci") => pn_color::DCI,
        Some(w) => bail!("white: d65, d60, d50 or dci, not '{w}'"),
    })
}
pub(super) fn run(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let id = a.clip("clip", app, seq)?;
    let c = seq.clip(id).context("no such clip")?.clone();
    ensure!(app.project().read_by(&c).is_some_and(|m| m.info.has_video()) && c.kind == ClipKind::Media, "clip:{id} shows no recording: a chart is solved on the light of a camera");
    let (mut of, white) = (chart_of(a)?, white_of(a)?);
    let t = match a.get("at") {
        Some(_) => a.time("at", app, seq)?.context("at")?,
        None => c.start + c.dur / 2,
    };
    ensure!(t >= c.start && t < c.end(), "at: that is not in clip:{id}");
    // the light of the picture as it comes, without any node
    let (w, h) = pn_engine::Engine::fit_size(seq, 960, 960);
    let o = RenderOpts { only: Some(id), output: Some(SPACE.into()), bypass_grades: true, bypass_fx: true, hide_subtitles: true, ..RenderOpts::new(w, h) };
    let mut p = (*app.project()).clone();
    // (what the project compresses of it is compressed before the node sees it)
    let renders = std::mem::replace(&mut p.color.drt, "none".into());
    // (whatever the clip is shown as: half seen through, fading, blending with what lies below)
    {
        let x = p.clip_mut(seq.id, id)?;
        ["opacity", "blend"].into_iter().for_each(|k| x.video.reset(k));
        (x.head, x.tail, x.enabled) = (None, None, true);
        x.set_fade_in(Time::ZERO);
        x.set_fade_out(Time::ZERO);
    }
    let p = std::sync::Arc::new(p);
    let s = p.seq(seq.id).context("no such timeline")?.clone();
    let img = exact(app.engine.picture(&pn_render::Plan::build(&p, &s, s.rate.snap_down(t), &o))?)?;
    let (parts, mut there) = (if a.get("quad").is_none() { blobs(&img) } else { vec![] }, None);
    if a.get("chart").is_none() && let Some((c, q)) = which(&img, &parts, white) {
        (of, there) = (c, Some(q))
    }
    // what the patches are to be: light, and what a display shows of it
    let light = of.light(GAMUT, white);
    let shown = match a.str("display") {
        None => None,
        Some(id) => {
            let d = crate::reasons::space(id)?;
            ensure!(pn_color::is_hdr(d.space) || !d.space.scene_referred(), "display: a display that shows the patches; {id} is of cameras");
            // as this clip is shown there: one of a camera is rendered, one that was made for a display already is not
            let o = RenderOpts { only: Some(c.id), output: Some(d.id.into()), hide_subtitles: true, ..RenderOpts::new(w, h) };
            let mut q = (*p).clone();
            q.color.drt = renders;
            let q = std::sync::Arc::new(q);
            let rendered = pn_render::Plan::build(&q, &s, s.rate.snap_down(t), &o);
            ensure!(q.color.drt != "none" || rendered.way(c.id, GAMUT).is_some(), "display: the project shows light without a rendering; solve for the light of the patches (without display)");
            let params = rendered.way(c.id, GAMUT).with_context(|| format!("clip:{} is not shown by the rendering of Pounce: a LUT shows it, a view of OpenColorIO, or its codes as they are; match the chart without display", c.id))?;
            let k = if pn_color::is_hdr(d.space) { q.color.paper_white as f64 / params.peak() } else { 1.0 };
            let m = GAMUT.to(d.space.gamut);
            let want = light.iter().map(|l| m.apply(*l).map(|x| (x * k).clamp(0.0, 1.0))).collect();
            Some(Shown { params, gamut: d.space.gamut, k, want })
        }
    };
    let quad = match a.get("quad") {
        Some(_) => {
            let v: Vec<P> = a.list("quad").iter().filter_map(|p| p.as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok()).collect();
            let q: [P; 4] = v.try_into().ok().context("quad: the four corners of the patches, [x, y] from 0 to 1 of the frame, beginning at the first patch of the chart, round as a clock")?;
            ensure!(q.iter().flatten().all(|x| (-0.5..=1.5).contains(x)), "quad: 0 to 1 of the frame");
            q
        }
        None if there.is_some() => there.unwrap_or_default(),
        None => find(&img, &parts, &of, &light).with_context(|| format!("no {} is found in the picture of clip:{id}: give its corners (quad), or a time at which it is seen (at)", if of.id == "custom" { "such chart".into() } else { of.id.clone() }))?.0,
    };
    let hm = chart::homography(quad).context("quad: its corners make no area")?;
    let mut seen = patches(&img, &hm, of.cols, of.rows());
    let lost = seen.iter().filter(|c| c[0].is_nan()).count();
    ensure!(lost * 4 <= seen.len(), "quad: {lost} of {} patches lie outside of the picture", seen.len());
    let mut x = solved(&seen, &light, &of).context("the patches say nothing: they are all alike there")?;
    // light that is brighter on one side of the chart is no colour of the camera: the patches count as they are in the middle of it
    if x.mean < 15.0 {
        for _ in 0..6 {
            let g = chart_shown::light_over(of.cols, &seen, &light, &x.m);
            seen.iter_mut().zip(g).for_each(|(s, g)| *s = s.map(|v| v / g));
            let Some(n) = solved(&seen, &light, &of) else { break };
            x = Solved { before: x.before, ..n }
        }
    }
    // (a clip has one look, and another one that it has stays)
    let has = app.project().resolve_pipeline(c.grade.as_deref(), app.project().read_by(&c).as_deref()).look;
    let own = has.is_empty() || has.strip_prefix("builtin:").is_some_and(pn_color::looks::is_chart);
    let mut table = Table::default();
    if let Some(s) = &shown {
        (x, table) = on_display(s, &seen, &x, &of, own);
        if !own && x.max > 3.0 {
            crate::value::warn(format!("the clip has a look ({}): the table that brings bright colours nearer is left out (look \"\" takes it off)", file_name(has.strip_prefix("builtin:").unwrap_or(&has))))
        }
    }
    let look = if table.points.is_empty() { String::new() } else { table.look() };
    ensure!(x.mean < 15.0, "what lies there is not this chart: after the best matrix the patches are {:.1} (ΔE2000) apart from it", x.mean);
    if x.mean > 4.0 {
        crate::value::warn(format!("the patches stay {:.1} (ΔE2000) from the chart in the mean: a reflection, a shadow or clipped patches, or another chart", x.mean))
    }
    // how bright it is is the exposure of the node, the rest its mixer (whose numbers go to 4)
    let gain = x.m.row(1).iter().sum::<f64>().abs().max(1e-4);
    let m = Mat3(x.m.0.map(|v| v / gain));
    let ((), info) = app.mutate(a, "Colour chart", |p| {
        // in front of all others, on the light of the camera: in the first graph, and in layers that work on the source
        let begins = |g: &Grade| -> Vec<Id> {
            let own = g.layers.iter().copied().filter(|l| g.node(*l).is_some_and(ed::compound::takes_source));
            std::iter::once(0).chain(own).collect()
        };
        let many = ed::graph_of(p, seq.id, id, ed::GraphOf::In(0)).map_or(1, |g| begins(&g).len());
        let fresh: Vec<Id> = (0..many).map(|_| p.new_id()).collect();
        ed::mutate_grade(p, seq.id, id, |g| {
            if own && (!look.is_empty() || g.pipeline.look.strip_prefix("builtin:").is_some_and(pn_color::looks::is_chart)) {
                (g.pipeline.look, g.pipeline.look_mix) = (look.clone(), 1.0)
            }
            let set = |n: &mut Node| {
                let s = schemas::node();
                n.params.set_text("node_space", SPACE);
                crate::value::put(&mut n.params, s, "exposure", [gain.log2() as f32, 0.0, 0.0, 0.0], None)?;
                for (k, key) in ["mix_r", "mix_g", "mix_b"].into_iter().enumerate() {
                    let r = m.row(k).map(|v| v as f32);
                    crate::value::put(&mut n.params, s, key, [r[0], r[1], r[2], 0.0], None)?
                }
                Ok(())
            };
            if g.is_flat() {
                return in_front(g, fresh[0], &set);
            }
            for (graph, new) in begins(g).into_iter().zip(fresh) {
                let mut part = ed::compound::part(g, graph);
                in_front(&mut part, new, &set)?;
                ed::compound::put(g, graph, part);
            }
            Ok(())
        })
    })?;
    let round = |v: f64| (v * 100.0).round() / 100.0;
    Ok(with(info, json!({"chart": of.id, "quad": quad.map(|p| p.map(|v| (v * 1e4).round() / 1e4)), "found": a.get("quad").is_none(), "delta_e": {"before": round(x.before), "mean": round(x.mean), "max": round(x.max), "patches": x.each.iter().map(|v| round(*v)).collect::<Vec<_>>()}, "exposure": round(gain.log2()), "table": table.points.len(), "matrix": (0..3).map(|k| m.row(k)).collect::<Vec<_>>()})).into())
}
/// Sets the node of a chart in a graph; a new one stands in front of all others.
fn in_front(g: &mut Grade, new: Id, set: &dyn Fn(&mut Node) -> Result<()>) -> Result<()> {
    let at = match g.nodes.iter().position(|n| n.label == LABEL && n.kind == NodeType::Corrector) {
        Some(i) => i,
        None => {
            let pos = g.nodes.iter().map(|n| n.pos).reduce(|a, b| if b[0] < a[0] { b } else { a }).unwrap_or([160.0, 0.0]);
            for n in g.nodes.iter_mut() {
                n.inputs.iter_mut().filter(|i| **i == 0).for_each(|i| *i = new)
            }
            g.nodes.insert(0, Node { id: new, label: LABEL.into(), inputs: vec![0], pos: [pos[0] - 160.0, pos[1]], ..Default::default() });
            if g.output == 0 {
                g.output = new
            }
            0
        }
    };
    set(&mut g.nodes[at])
}
