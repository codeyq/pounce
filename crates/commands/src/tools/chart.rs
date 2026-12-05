//! `grade op=chart` (color-chart): a colour chart in the picture, where it is and which way up, and the matrix that makes its patches what they are.
use super::view::exact;
use super::*;
use pn_color::chart::{self, Chart};
use pn_color::{Gamut, Mat3};
use pn_media::Image as Img;
use pn_model::edit as ed;
use pn_render::RenderOpts;

/// The node of the chart, known by its label: the next solution takes its place.
pub(crate) const LABEL: &str = "Color chart";
/// The space of the numbers that the matrix works on: light.
const SPACE: &str = "linear-rec2020";
const GAMUT: Gamut = Gamut::Rec2020;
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
/// What a display shows of light, and what it is to show of every patch (1 = its peak; white is `k` of it).
struct Shown {
    params: pn_color::DrtParams,
    gamut: Gamut,
    k: f64,
    codes: Vec<[f64; 3]>,
}
impl Shown {
    fn lab(&self, v: [f64; 3]) -> [f64; 3] {
        chart::lab(self.gamut, pn_color::D65, v.map(|x| x / self.k))
    }
    /// Light as the node makes it and the display shows it.
    fn of(&self, x: &[f64; 9], light: [f64; 3]) -> [f64; 3] {
        self.lab(self.params.render(Mat3(*x).apply(light)))
    }
    /// The matrix that a rendering shows nearest, from one for the light that it would need for each patch by itself (none makes all of that: a rendering takes purity
    /// from bright colours): least squares of what is seen, greys twice (Levenberg 1944, Marquardt 1963). How far off is told of the display.
    fn nearer(&self, seen: &[[f64; 3]], from: &Solved, of: &Chart) -> Solved {
        let used: Vec<usize> = (0..seen.len()).filter(|k| seen[*k].iter().all(|v| v.is_finite())).collect();
        let to: Vec<[f64; 3]> = self.codes.iter().map(|c| self.lab(*c)).collect();
        let off = |x: &[f64; 9]| -> Vec<f64> {
            let mut out = Vec::with_capacity(used.len() * 3);
            for k in &used {
                let (g, w) = (self.of(x, seen[*k]), if of.neutral(*k) { 2f64.sqrt() } else { 1.0 });
                out.extend((0..3).map(|c| (g[c] - to[*k][c]) * w))
            }
            out
        };
        let sum = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>();
        let mut x = from.m.0;
        let mut r = off(&x);
        let mut damp = 1e-2;
        for _ in 0..80 {
            let size = x.iter().map(|v| v.abs()).fold(0.0, f64::max).max(1e-6);
            let h = size * 1e-5;
            let d: Vec<Vec<f64>> = (0..9)
                .map(|i| {
                    let mut n = x;
                    n[i] += h;
                    off(&n).iter().zip(&r).map(|(a, b)| (a - b) / h).collect()
                })
                .collect();
            let mut better = false;
            for _ in 0..8 {
                let mut a = [[0.0f64; 10]; 9];
                for i in 0..9 {
                    (0..9).for_each(|j| a[i][j] = d[i].iter().zip(&d[j]).map(|(x, y)| x * y).sum());
                    a[i][i] *= 1.0 + damp;
                    a[i][9] = -d[i].iter().zip(&r).map(|(x, y)| x * y).sum::<f64>()
                }
                let Some(step) = eliminated(&mut a) else { break };
                let mut n = x;
                (0..9).for_each(|i| n[i] += step[i]);
                let q = off(&n);
                if sum(&q).is_finite() && sum(&q) < sum(&r) {
                    better = sum(&r) - sum(&q) > 1e-9 * sum(&r);
                    (x, r) = (n, q);
                    damp = (damp * 0.3).max(1e-9);
                    break;
                }
                damp *= 4.0
            }
            if !better {
                break;
            }
        }
        let each: Vec<f64> = (0..seen.len()).map(|k| de(self.of(&x, seen[k]), to[k])).collect();
        // before: with the light of the picture as bright as it should be
        let g = from.m.row(1).iter().sum::<f64>().abs();
        let plain = [g, 0.0, 0.0, 0.0, g, 0.0, 0.0, 0.0, g];
        let before = (0..seen.len()).map(|k| de(self.of(&plain, seen[k]), to[k])).sum::<f64>() / seen.len() as f64;
        let mean = each.iter().sum::<f64>() / each.len() as f64;
        Solved { m: Mat3(x), before, mean, max: each.iter().copied().fold(0.0, f64::max), each }
    }
}
/// The solution of nine equations, rows with their right side.
fn eliminated(a: &mut [[f64; 10]; 9]) -> Option<[f64; 9]> {
    for i in 0..9 {
        let p = (i..9).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-14 {
            return None;
        }
        for k in (0..9).filter(|k| *k != i) {
            let f = a[k][i] / a[i][i];
            for j in i..10 {
                a[k][j] -= f * a[i][j]
            }
        }
    }
    Some(std::array::from_fn(|i| a[i][9] / a[i][i]))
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
    out.truncate(400);
    out
}
/// Even parts as a lattice, from one of them on: which place of it each is. The steps follow the perspective.
fn lattice(b: &[Blob], from: usize, u: P, v: P) -> std::collections::HashMap<(i32, i32), usize> {
    let mut at: std::collections::HashMap<(i32, i32), usize> = [((0, 0), from)].into();
    let mut step: std::collections::HashMap<(i32, i32), (P, P)> = [((0, 0), (u, v))].into();
    let mut todo = std::collections::VecDeque::from([(0, 0)]);
    let mut used = std::collections::HashSet::from([from]);
    while let Some(c) = todo.pop_front() {
        let (here, (u, v)) = (b[at[&c]].at, step[&c]);
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (c.0 + di, c.1 + dj);
            if at.contains_key(&n) || n.0.abs() > 6 || n.1.abs() > 6 {
                continue;
            }
            let s = if di != 0 { [u[0] * di as f64, u[1] * di as f64] } else { [v[0] * dj as f64, v[1] * dj as f64] };
            let want = [here[0] + s[0], here[1] + s[1]];
            let len = s[0].hypot(s[1]);
            let near = (0..b.len()).filter(|k| !used.contains(k)).map(|k| ((b[k].at[0] - want[0]).hypot(b[k].at[1] - want[1]), k)).min_by(|x, y| x.0.total_cmp(&y.0));
            let Some((d, k)) = near.filter(|x| x.0 < 0.28 * len) else { continue };
            let _ = d;
            let r = b[k].area / b[at[&c]].area;
            if !(0.3..3.3).contains(&r) {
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
/// The corners of the patches of a chart in the picture (0 to 1; top left of the chart first, then round as a clock), and how well it fits.
fn find(img: &Img, of: &Chart, want: &[[f64; 3]]) -> Option<([P; 4], f64)> {
    let b = blobs(img);
    let (cols, rows) = (of.cols as i32, of.rows() as i32);
    let mut best: Option<([P; 4], f64)> = None;
    let mut tried: std::collections::HashSet<Vec<usize>> = Default::default();
    for s in 0..b.len().min(60) {
        // its neighbours: two steps that lead to others, about square
        let mut near: Vec<(f64, usize)> = (0..b.len()).filter(|k| *k != s && (0.3..3.3).contains(&(b[*k].area / b[s].area))).map(|k| ((b[k].at[0] - b[s].at[0]).hypot(b[k].at[1] - b[s].at[1]), k)).collect();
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
                let l = lattice(&b, s, u, v);
                let mut key: Vec<usize> = l.values().copied().collect();
                key.sort();
                if (l.len() as i32) < cols * rows * 2 / 3 || !tried.insert(key) {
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
    // a lattice of something else does not come to the colours of a chart
    best.filter(|b| b.1 < 8.0)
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
    let (of, white) = (chart_of(a)?, white_of(a)?);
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
    p.color.drt = "none".into();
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
    // what the patches are to be: light, or codes of a display
    let light = of.light(GAMUT, white);
    let mut shown: Option<Shown> = None;
    let want: Vec<[f64; 3]> = match a.str("display") {
        None => light.clone(),
        Some(id) => {
            let d = crate::reasons::space(id)?;
            ensure!(!d.space.scene_referred(), "display: a display that shows the patches; {id} is of cameras");
            let r = pn_render::Rendering { drt: pn_color::Drt::parse(&app.project().color.drt), peak: app.project().color.peak_nits, white: app.project().color.paper_white, contrast: app.project().color.contrast, ..Default::default() };
            ensure!(r.drt != pn_color::Drt::None, "display: the project shows light without a rendering; solve for the light of the patches (without display)");
            let params = r.params(GAMUT, d.space);
            let k = if pn_color::is_hdr(d.space) { r.white as f64 / params.peak } else { 1.0 };
            let m = GAMUT.to(d.space.gamut);
            let codes: Vec<[f64; 3]> = light.iter().map(|l| m.apply(*l).map(|x| (x * k).clamp(0.0, 1.0))).collect();
            let want = codes.iter().map(|c| unrendered(&params, *c)).collect();
            shown = Some(Shown { params, gamut: d.space.gamut, k, codes });
            want
        }
    };
    let quad = match a.get("quad") {
        Some(_) => {
            let v: Vec<P> = a.list("quad").iter().filter_map(|p| p.as_array()?.iter().filter_map(Value::as_f64).collect::<Vec<_>>().try_into().ok()).collect();
            let q: [P; 4] = v.try_into().ok().context("quad: the four corners of the patches, [x, y] from 0 to 1 of the frame, beginning at the first patch of the chart, round as a clock")?;
            ensure!(q.iter().flatten().all(|x| (-0.5..=1.5).contains(x)), "quad: 0 to 1 of the frame");
            q
        }
        None => find(&img, &of, &light).with_context(|| format!("no {} is found in the picture of clip:{id}: give its corners (quad), or a time at which it is seen (at)", if of.id == "custom" { "such chart".into() } else { of.id.clone() }))?.0,
    };
    let hm = chart::homography(quad).context("quad: its corners make no area")?;
    let seen = patches(&img, &hm, of.cols, of.rows());
    let lost = seen.iter().filter(|c| c[0].is_nan()).count();
    ensure!(lost * 4 <= seen.len(), "quad: {lost} of {} patches lie outside of the picture", seen.len());
    let mut x = solved(&seen, &want, &of).context("the patches say nothing: they are all alike there")?;
    if let Some(s) = &shown {
        x = s.nearer(&seen, &x, &of)
    }
    ensure!(x.mean < 15.0, "what lies there is not this chart: after the best matrix the patches are {:.1} (ΔE2000) apart from it", x.mean);
    if x.mean > 4.0 {
        crate::value::warn(format!("the patches stay {:.1} (ΔE2000) from the chart in the mean: a reflection, a shadow or clipped patches, or another chart", x.mean))
    }
    // how bright it is is the exposure of the node, the rest its mixer (whose numbers go to 4)
    let gain = x.m.row(1).iter().sum::<f64>().abs().max(1e-4);
    let m = Mat3(x.m.0.map(|v| v / gain));
    let ((), info) = app.mutate(a, "Color chart", |p| {
        // in front of all others, on the light of the camera: in the first graph, and in layers that work on the source
        let begins = |g: &Grade| -> Vec<Id> {
            let own = g.layers.iter().copied().filter(|l| g.node(*l).is_some_and(ed::compound::takes_source));
            std::iter::once(0).chain(own).collect()
        };
        let many = ed::graph_of(p, seq.id, id, ed::GraphOf::In(0)).map_or(1, |g| begins(&g).len());
        let fresh: Vec<Id> = (0..many).map(|_| p.new_id()).collect();
        ed::mutate_grade(p, seq.id, id, |g| {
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
    Ok(with(info, json!({"chart": of.id, "quad": quad.map(|p| p.map(|v| (v * 1e4).round() / 1e4)), "found": a.get("quad").is_none(), "delta_e": {"before": round(x.before), "mean": round(x.mean), "max": round(x.max), "patches": x.each.iter().map(|v| round(*v)).collect::<Vec<_>>()}, "exposure": round(gain.log2()), "matrix": (0..3).map(|k| m.row(k)).collect::<Vec<_>>()})).into())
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
/// Light that the rendering shows as `want` (display light, 1 = peak).
fn unrendered(p: &pn_color::DrtParams, want: [f64; 3]) -> [f64; 3] {
    if let Some(l) = p.unrender(want) {
        return l;
    }
    let back = p.to_display.inverse();
    let inv = |x: f64| p.ts.inv(x * p.peak).clamp(0.0, 200.0);
    let mut d = want.map(inv);
    let mut best = (f64::MAX, back.apply(d));
    for _ in 0..80 {
        let v = back.apply(d);
        let e = p.render(v);
        let err = (0..3).map(|c| (e[c] - want[c]).abs()).fold(0.0, f64::max);
        if err < best.0 {
            best = (err, v)
        }
        (0..3).for_each(|c| {
            let r = (inv(want[c]) + 1e-4) / (inv(e[c]) + 1e-4);
            d[c] = (d[c] * r.clamp(0.25, 4.0).powf(0.7) + if d[c] <= 0.0 { 1e-5 } else { 0.0 }).min(400.0)
        })
    }
    best.1
}
