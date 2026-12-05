//! `grade op=match` by the statistics of the working space (color-match): exposure, white, contrast and saturation of the first corrector until the numbers of
//! a clip are those of the reference; by its palette too: the hues, their saturation and their lightness, as hue curves of a node of its own.
use super::view::exact;
use super::*;
use crate::key_pick::{KeyColor, key_color};
use pn_media::Image as Img;
use pn_model::edit as ed;
use pn_render::RenderOpts;

/// The node of the palette, known by its label: the next match takes its place.
pub(crate) const PALETTE: &str = "Palette match";
/// What a picture is, in codes of the space it was rendered in.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(super) struct Numbers {
    median: f64,
    spread: f64,
    cb: f64,
    cr: f64,
    sat: f64,
}
const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];
fn seen(img: &Img) -> impl Iterator<Item = [f64; 3]> {
    img.px.iter().filter(|p| p[3] >= 0.5 && p.iter().all(|v| v.is_finite())).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])
}
impl Numbers {
    /// `neutral`: the white is that of what is nearly grey in this space, and the saturation counts nothing (a palette has its own).
    pub(super) fn of(img: &Img, neutral: Option<pn_color::ColorSpace>) -> Result<Numbers> {
        let (mut y, mut n, mut all) = (Vec::with_capacity(img.px.len()), Numbers::default(), 0.0);
        let to = neutral.map(|s| s.gamut.to(pn_color::Gamut::Rec709));
        for c in seen(img) {
            let l = (0..3).map(|k| c[k] * LUMA[k]).sum::<f64>();
            let (cb, cr) = ((c[2] - l) / 1.8556, (c[0] - l) / 1.5748);
            y.push(l as f32);
            let w = match neutral.zip(to.as_ref()) {
                Some((s, to)) => 1.001 - ((key_color(s, to, c.map(|v| v as f32)).s as f64 - 0.03) / 0.07).clamp(0.0, 1.0),
                None => 1.0,
            };
            all += w;
            (n.cb, n.cr, n.sat) = (n.cb + w * cb, n.cr + w * cr, n.sat + cb.hypot(cr));
        }
        ensure!(!y.is_empty(), "there is no picture to go by");
        y.sort_by(f32::total_cmp);
        let at = |q: f64| y[((y.len() - 1) as f64 * q).round() as usize] as f64;
        Ok(Numbers { median: at(0.5), spread: at(0.95) - at(0.05), cb: n.cb / all, cr: n.cr / all, sat: if neutral.is_some() { 0.0 } else { n.sat / y.len() as f64 } })
    }
    fn vec(&self) -> [f64; 5] {
        [self.median, self.spread, self.cb, self.cr, self.sat]
    }
    /// How far apart two pictures are, as numbers.
    pub(super) fn apart(&self, o: &Numbers) -> f64 {
        let (a, b) = (self.vec(), o.vec());
        (0..5).map(|i| ((a[i] - b[i]) * [1.0, 0.5, 3.0, 3.0, 1.0][i]).powi(2)).sum::<f64>().sqrt()
    }
}
pub(super) const NEUTRAL: [f32; 5] = [0.0, 0.0, 0.0, 1.0, 1.0];
const LIMITS: [[f32; 2]; 5] = [[-4.0, 4.0], [-120.0, 120.0], [-100.0, 100.0], [0.6, 1.8], [0.4, 1.8]];
/// The options of a picture of one clip in a space.
pub(super) fn opts(seq: &Sequence, space: &str, clip: Id, side: u32) -> RenderOpts {
    let (w, h) = pn_engine::Engine::fit_size(seq, side, side);
    RenderOpts { only: Some(clip), output: Some(space.to_string()), ..RenderOpts::new(w, h) }
}
fn picture(app: &App, p: Project, seq: Id, t: Time, o: &RenderOpts) -> Result<Img> {
    let p = std::sync::Arc::new(p);
    let s = p.seq(seq).context("no such timeline")?.clone();
    exact(app.engine.picture(&pn_render::Plan::build(&p, &s, s.rate.snap_down(t), o))?)
}
/// Exposure, temperature, tint, contrast and saturation with which a picture has these numbers; what it had, and has then.
pub(super) fn solve(app: &App, seq: &SequenceRef, c: &ClipRef, space: &str, want: &Numbers, k: f64, neutral: bool) -> Result<([f32; 5], Numbers, Numbers)> {
    solve_in(app, &app.begun(), seq, c, space, want, k, neutral, &LIMITS)
}
/// The same in another state of the project, each value within limits; one that has no room stays as it is. Without room for temperature and tint the white
/// of the picture is none of what is compared.
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_in(app: &App, base: &Project, seq: &SequenceRef, c: &ClipRef, space: &str, want: &Numbers, k: f64, neutral: bool, limits: &[[f32; 2]; 5]) -> Result<([f32; 5], Numbers, Numbers)> {
    let fixed = |i: usize| limits[i][0] == limits[i][1];
    let seen = |n: Numbers| if fixed(1) && fixed(2) { Numbers { cb: 0.0, cr: 0.0, ..n } } else { n };
    let want = &seen(*want);
    let (t, o) = (c.start + c.dur / 2, opts(seq, space, c.id, 480));
    let at = |v: &[f32; 5]| -> Result<Numbers> {
        let mut p = base.clone();
        super::view::apply_basic(&mut p, seq.id, c.id, v)?;
        Ok(seen(Numbers::of(&picture(app, p, seq.id, t, &o)?, neutral.then(|| pn_color::space(space)))?))
    };
    let mut v = NEUTRAL;
    let before = at(&v)?;
    let mut now = before;
    let mut damp = 1e-3;
    for _ in 0..6 {
        if now.apart(want) < 1e-3 {
            break;
        }
        // how the numbers follow each value, here
        let step = [0.12f32, 6.0, 6.0, 0.04, 0.04];
        let mut j = [[0f64; 5]; 5];
        for i in (0..5).filter(|i| !fixed(*i)) {
            let mut x = v;
            x[i] += if x[i] + step[i] > limits[i][1] { -step[i] } else { step[i] };
            let n = at(&x)?;
            let d = (x[i] - v[i]) as f64 / step[i] as f64;
            for r in 0..5 {
                j[r][i] = (n.vec()[r] - now.vec()[r]) / d
            }
        }
        let e: [f64; 5] = std::array::from_fn(|r| want.vec()[r] - now.vec()[r]);
        let mut better = false;
        for _ in 0..4 {
            let d = damped(&j, &e, damp);
            let x: [f32; 5] = std::array::from_fn(|i| (v[i] + (d[i].clamp(-12.0, 12.0) as f32) * step[i]).clamp(limits[i][0], limits[i][1]));
            let n = at(&x)?;
            if n.apart(want) < now.apart(want) {
                (v, now, better) = (x, n, true);
                damp = (damp * 0.3).max(1e-6);
                break;
            }
            damp *= 8.0;
        }
        if !better {
            break;
        }
    }
    if k < 1.0 {
        for (x, n) in v.iter_mut().zip(NEUTRAL) {
            *x = n + (*x - n) * k as f32
        }
        now = at(&v)?
    }
    Ok((v, before, now))
}
/// Least squares with a damped diagonal.
fn damped(j: &[[f64; 5]; 5], e: &[f64; 5], damp: f64) -> [f64; 5] {
    let mut a = [[0f64; 6]; 5];
    for r in 0..5 {
        for c in 0..5 {
            a[r][c] = (0..5).map(|k| j[k][r] * j[k][c]).sum()
        }
        a[r][5] = (0..5).map(|k| j[k][r] * e[k]).sum();
    }
    let top = (0..5).map(|i| a[i][i]).fold(0.0, f64::max);
    (0..5).for_each(|i| a[i][i] += damp * a[i][i] + 1e-9 * top + 1e-15);
    for i in 0..5 {
        let p = (i..5).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap_or(i);
        a.swap(i, p);
        if a[i][i].abs() < 1e-300 {
            return [0.0; 5];
        }
        for r in 0..5 {
            if r != i {
                let f = a[r][i] / a[i][i];
                (i..6).for_each(|c| a[r][c] -= f * a[i][c])
            }
        }
    }
    std::array::from_fn(|i| a[i][5] / a[i][i])
}

// ------------------------------------------------------------------ the palette
/// Bins of hue that families of colours are found in.
const BINS: usize = 120;
/// Families that are one when they are nearer than this, and that are the same in two pictures when they are nearer than that.
const ONE: f64 = 0.02;
const SAME: f64 = 0.12;
fn turn(from: f64, to: f64) -> f64 {
    (to - from + 0.5).rem_euclid(1.0) - 0.5
}
/// How far a colour counts as one (as hue curves count it).
fn colour(s: f64) -> f64 {
    let t = ((s - 0.02) / 0.18).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// A picture as hue, saturation (as they are seen) and luma (a code of its space).
fn tones(img: &Img, space: pn_color::ColorSpace) -> Vec<[f64; 3]> {
    let to = space.gamut.to(pn_color::Gamut::Rec709);
    seen(img)
        .map(|c| {
            let k: KeyColor = key_color(space, &to, c.map(|v| v as f32));
            [k.h as f64, k.s as f64, (0..3).map(|i| c[i] * LUMA[i]).sum()]
        })
        .collect()
}
/// The mean hue (from `at`), saturation and luma of weighted tones.
fn mean(v: impl Iterator<Item = ([f64; 3], f64)>, at: f64) -> Option<[f64; 3]> {
    let (mut s, mut n) = ([0f64; 3], 0.0);
    for (t, w) in v {
        (s[0], s[1], s[2], n) = (s[0] + w * turn(at, t[0]), s[1] + w * t[1], s[2] + w * t[2], n + w);
    }
    (n > 0.0).then(|| [(at + s[0] / n).rem_euclid(1.0), s[1] / n, s[2] / n])
}
/// The families of colours of a picture: peaks of its hues. For every bin the family it belongs to, and the mean of each.
fn families(t: &[[f64; 3]]) -> (Vec<Option<usize>>, Vec<([f64; 3], f64)>) {
    let bin = |h: f64| ((h * BINS as f64) as usize).min(BINS - 1);
    let mut raw = vec![0.0; BINS];
    t.iter().for_each(|t| raw[bin(t[0])] += colour(t[1]));
    let smooth: Vec<f64> = (0..BINS).map(|i| [(0usize, 3.0), (1, 2.0), (2, 1.0)].iter().map(|(d, w)| if *d == 0 { w * raw[i] } else { w * (raw[(i + d) % BINS] + raw[(i + BINS - d) % BINS]) }).sum::<f64>() / 9.0).collect();
    let top = smooth.iter().copied().fold(0.0, f64::max);
    // uphill from every bin to its peak
    let up = |i: usize| {
        let (l, r) = ((i + BINS - 1) % BINS, (i + 1) % BINS);
        let best = if smooth[l] > smooth[r] { l } else { r };
        if smooth[best] > smooth[i] { best } else { i }
    };
    let peak = |mut i: usize| {
        for _ in 0..BINS {
            let n = up(i);
            if n == i {
                break;
            }
            i = n
        }
        i
    };
    let least = 2e-3 * t.len() as f64;
    let mut peaks: Vec<usize> = vec![];
    let mut of = vec![None; BINS];
    for i in 0..BINS {
        let p = peak(i);
        if smooth[i] <= 0.0 || smooth[p] < 0.03 * top {
            continue;
        }
        let near = peaks.iter().position(|q| *q == p || turn(*q as f64 / BINS as f64, p as f64 / BINS as f64).abs() < ONE);
        of[i] = Some(near.unwrap_or_else(|| {
            peaks.push(p);
            peaks.len() - 1
        }))
    }
    let all: Vec<Option<([f64; 3], f64)>> = (0..peaks.len())
        .map(|f| {
            let mine = || t.iter().filter(|t| of[bin(t[0])] == Some(f)).map(|t| (*t, colour(t[1])));
            let much = mine().map(|x| x.1).sum::<f64>();
            mean(mine(), (peaks[f] as f64 + 0.5) / BINS as f64).filter(|_| much > least).map(|m| (m, much / t.len() as f64))
        })
        .collect();
    // (what is too little of the picture is none)
    let place: Vec<Option<usize>> = all.iter().scan(0, |n, f| Some(f.is_some().then(|| { *n += 1; *n - 1 }))).collect();
    of.iter_mut().for_each(|o| *o = o.and_then(|f| place[f]));
    (of, all.into_iter().flatten().collect())
}
/// The families of two pictures that are the same: in the same order around the circle, as near to each other and as much of the picture as can be, all together.
fn pairs(a: &[([f64; 3], f64)], b: &[([f64; 3], f64)]) -> Vec<Option<usize>> {
    const ALONE: f64 = 0.07;
    let order = |v: &[([f64; 3], f64)]| {
        let mut o: Vec<usize> = (0..v.len()).collect();
        o.sort_by(|x, y| v[*x].0[0].total_cmp(&v[*y].0[0]));
        o
    };
    let (oa, ob) = (order(a), order(b));
    let (n, m) = (oa.len(), ob.len());
    let mut best: (f64, Vec<Option<usize>>) = (f64::MAX, vec![None; n]);
    for r in 0..m.max(1) {
        let cost = |i: usize, j: usize| {
            let (x, y) = (&a[oa[i]], &b[ob[(j + r) % m]]);
            let d = turn(x.0[0], y.0[0]).abs();
            if d < SAME { d + 0.02 * (x.1 / y.1).ln().abs() } else { f64::MAX }
        };
        let mut dp = vec![vec![0.0; m + 1]; n + 1];
        for i in 0..=n {
            for j in 0..=m {
                if i == 0 || j == 0 {
                    dp[i][j] = (i + j) as f64 * ALONE;
                    continue;
                }
                dp[i][j] = (dp[i - 1][j] + ALONE).min(dp[i][j - 1] + ALONE).min(dp[i - 1][j - 1] + cost(i - 1, j - 1));
            }
        }
        if dp[n][m] >= best.0 {
            continue;
        }
        let (mut i, mut j, mut p) = (n, m, vec![None; n]);
        while i > 0 && j > 0 {
            if dp[i][j] == dp[i - 1][j - 1] + cost(i - 1, j - 1) {
                p[oa[i - 1]] = Some(ob[(j - 1 + r) % m]);
                (i, j) = (i - 1, j - 1)
            } else if dp[i][j] == dp[i - 1][j] + ALONE {
                i -= 1
            } else {
                j -= 1
            }
        }
        best = (dp[n][m], p);
    }
    best.1
}
/// What the hue curves do at a hue: turns, a factor, a step of the code.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Shift {
    at: f64,
    hue: f64,
    sat: f64,
    lum: f64,
}
pub(super) fn curves(b: &[Shift]) -> Curves {
    let mut b = b.to_vec();
    b.sort_by(|x, y| x.at.total_cmp(&y.at));
    let round = |v: f64| ((v * 1e4).round() / 1e4) as f32;
    let line = |f: &dyn Fn(&Shift) -> f64| -> Curve {
        let v: Curve = b.iter().map(|q| [round(q.at), round(f(q).clamp(0.0, 1.0))]).collect();
        if v.iter().all(|p| (p[1] - 0.5).abs() < 2e-3) { vec![] } else { v }
    };
    Curves { hue_hue: line(&|q| 0.5 + q.hue * 3.0), hue_sat: line(&|q| 0.5 * q.sat), hue_lum: line(&|q| 0.5 + q.lum * 2.0), ..Default::default() }
}
/// The node of the palette with these curves, behind the last one.
pub(super) fn put_palette(p: &mut Project, seq: Id, clip: Id, c: &Curves) -> Result<()> {
    ed::mutate_grade(p, seq, clip, |_| Ok(()))?;
    let g = p.seq(seq).and_then(|s| s.clip(clip)).and_then(|c| c.grade.clone()).context("no grade")?;
    let n = match g.nodes.iter().find(|n| n.label == PALETTE && n.kind == NodeType::Corrector && n.shared.is_empty()) {
        Some(n) => n.id,
        None => ed::add_node(p, seq, clip, NodeType::Corrector, g.output, false, false)?,
    };
    ed::mutate_graph(p, seq, clip, n, |g| {
        let x = crate::there::node(g, n)?;
        x.label = PALETTE.into();
        x.curves = c.clone();
        Ok(())
    })
}
/// The palette of a clip, whose first corrector has `v`, against that of the reference: the curves, how many families both pictures have, how far apart they were and
/// are.
pub(super) fn palette(app: &App, seq: &SequenceRef, c: &ClipRef, space: &str, v: &[f32; 5], want: &Img, k: f64) -> Result<(Curves, usize, f64, f64)> {
    let (t, o, base, sp) = (c.start + c.dur / 2, opts(seq, space, c.id, 480), app.begun(), pn_color::space(space));
    let with = |q: &Curves| -> Result<Vec<[f64; 3]>> {
        let mut p = (*base).clone();
        super::view::apply_basic(&mut p, seq.id, c.id, v)?;
        put_palette(&mut p, seq.id, c.id, q)?;
        Ok(tones(&picture(app, p, seq.id, t, &o)?, sp))
    };
    let mine = with(&Curves::default())?;
    let ((of, here), (_, there)) = (families(&mine), families(&tones(want, sp)));
    let pair: Vec<Option<[f64; 3]>> = pairs(&here, &there).into_iter().map(|j| j.map(|j| there[j].0)).collect();
    let mut b: Vec<Shift> = here.iter().map(|f| Shift { at: f.0[0], hue: 0.0, sat: 1.0, lum: 0.0 }).collect();
    let bin = |h: f64| ((h * BINS as f64) as usize).min(BINS - 1);
    // what a family of the picture that comes in becomes, against its own of the reference
    let off = |out: &[[f64; 3]], i: usize| -> Option<[f64; 3]> {
        let want = pair[i]?;
        let m = mean(out.iter().zip(&mine).filter(|(_, t)| of[bin(t[0])] == Some(i)).map(|(o, t)| (*o, colour(t[1]))), want[0])?;
        Some([turn(m[0], want[0]), want[1] / m[1].max(1e-3), want[2] - m[2]])
    };
    let far = |out: &[[f64; 3]]| -> f64 { (0..here.len()).filter_map(|i| off(out, i)).map(|d| ((d[0] * 6.0).powi(2) + (d[1] - 1.0).powi(2) + (d[2] * 4.0).powi(2)).sqrt()).sum::<f64>() };
    let known = |b: &[Shift]| -> Vec<Shift> { b.iter().zip(&pair).filter(|x| x.1.is_some()).map(|x| *x.0).collect() };
    let before = far(&mine);
    let (mut best, mut least) = (b.clone(), before);
    let mut out = mine.clone();
    for _ in 0..6 {
        for (i, s) in b.iter_mut().enumerate() {
            let Some(d) = off(&out, i) else { continue };
            *s = Shift { hue: (s.hue + 0.8 * d[0]).clamp(-1.0 / 6.0, 1.0 / 6.0), sat: (s.sat * d[1].clamp(0.5, 2.0).powf(0.8)).clamp(0.0, 2.0), lum: (s.lum + 0.8 * d[2]).clamp(-0.25, 0.25), ..*s }
        }
        out = with(&curves(&known(&b)))?;
        let f = far(&out);
        if f < least {
            (best, least) = (b.clone(), f)
        }
    }
    let mut best = known(&best);
    best.iter_mut().for_each(|q| *q = Shift { hue: q.hue * k, sat: 1.0 + (q.sat - 1.0) * k, lum: q.lum * k, ..*q });
    // (a family of one picture alone goes with its neighbours)
    Ok((curves(&best), pair.iter().flatten().count(), before, least))
}
