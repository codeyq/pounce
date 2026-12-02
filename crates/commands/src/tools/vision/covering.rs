//! Where something that is to be covered is in every frame, and whether a picture shows it: what is read is followed with its own speed, what lies between
//! readings is followed in the picture, and past the ends it goes on with a margin that grows with the time in which it was not seen.
use super::*;
use pn_vision::apple::TextLine;
use pn_vision::frames::Ctl;
use pn_vision::geom::Box2;
use pn_vision::object::track_box;
use pn_vision::track::Status;

/// What was read of one thing, by frame.
pub(super) struct Path {
    pub at: Vec<(i64, Box2)>,
    pub text: String,
    pub sure: f32,
    /// Readings that are what is looked for by themselves.
    pub full: usize,
    /// Readings that are no guess (of screens: what is none by its look alone is a guess).
    pub known: usize,
}
/// The "text" of a screen: it has none, and is told from another one by its place alone.
pub(super) const SCREEN: &str = "\u{25ad}";
/// A screen as a line, for `paths`.
pub(super) fn screen(x: &pn_vision::screens::Screen) -> TextLine {
    TextLine { text: SCREEN.into(), confidence: x.confidence, bounds: x.bounds, quad: x.quad }
}
fn alnum(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect()
}
fn moved(b: &Box2, d: [f32; 2]) -> Box2 {
    Box2::new(b.x + d[0], b.y + d[1], b.w, b.h)
}
/// Speed at one end of what was read, by frame: of the last five readings there, as far as they are near each other.
pub(super) fn speed(at: &[(i64, Box2)], end: bool) -> [f32; 2] {
    let n = at.len().min(5);
    let v = if end { &at[at.len() - n..] } else { &at[..n] };
    let (Some(a), Some(b)) = (v.first(), v.last()) else { return [0.0; 2] };
    if b.0 <= a.0 || b.0 - a.0 > 30 {
        return [0.0; 2];
    }
    // the middle of the steps: one wrong reading moves nothing
    let mut step = |k: usize| {
        let mut s: Vec<f32> = v.windows(2).map(|w| (w[1].1.center()[k] - w[0].1.center()[k]) / (w[1].0 - w[0].0).max(1) as f32).collect();
        s.sort_by(f32::total_cmp);
        if s.len() % 2 == 1 { s[s.len() / 2] } else { (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0 }
    };
    [step(0), step(1)]
}
impl Path {
    /// Of a screen: it is one, not only something that may be one. (A sheet of paper that looks like one for a moment is none.)
    pub fn is_screen(&self) -> bool {
        self.known >= 2.max(self.at.len() / 4) || self.known == self.at.len()
    }
    fn expected(&self, f: i64) -> Box2 {
        let end = f > self.at[0].0;
        let x = if end { self.at[self.at.len() - 1] } else { self.at[0] };
        let v = speed(&self.at, end);
        let n = (f - x.0) as f32;
        moved(&x.1, [v[0] * n, v[1] * n])
    }
    /// How far a line is from being this thing in frame `f`; None: it is not.
    fn fits(&self, f: i64, l: &TextLine, full: bool) -> Option<f32> {
        let b = self.expected(f);
        let (c, e) = (l.bounds.center(), b.center());
        let d = (c[0] - e[0]).hypot(c[1] - e[1]);
        let alike = pn_vision::text::likeness(&self.text, &l.text);
        let (mine, its) = (alnum(&self.text), alnum(&l.text));
        // a part of it, at the edge of the picture or behind something, and it with something beside it
        let part = its.chars().count() >= 2 && (mine.contains(&its) || its.contains(&mine));
        let tall = (0.45..2.2).contains(&(l.bounds.h / b.h.max(1e-4)));
        let here = d < b.w.max(l.bounds.w) * 0.8;
        if self.text == SCREEN {
            let wide = (0.45..2.2).contains(&(l.bounds.w / b.w.max(1e-4)));
            return (tall && wide && (here && d < 0.2 || l.bounds.iou(&b) > 0.2)).then_some(d);
        }
        let ok = if full { alike > 0.5 && d < 0.25 || here } else { tall && here && (part || alike > 0.3 || l.bounds.iou(&b) > 0.3) };
        ok.then_some(d - 0.1 * alike)
    }
}
/// Things from reading to reading, forward and then backward from where they were first read: what is looked for (`is`) begins one, any other text
/// can be a part of one.
pub(super) fn paths(fps: f64, lines: &[(i64, Vec<TextLine>)], is: impl Fn(&TextLine) -> bool) -> Vec<Path> {
    let gap = (fps * 1.2) as i64;
    let mut used: Vec<Vec<bool>> = lines.iter().map(|l| vec![false; l.1.len()]).collect();
    let mut open: Vec<Path> = vec![];
    let take = |o: &mut Path, f: i64, ls: &[TextLine], used: &mut [bool], whole: bool| {
        let best = ls.iter().enumerate().filter(|(k, l)| !used[*k] && is(l) == whole).filter_map(|(k, l)| o.fits(f, l, whole).map(|c| (c, k))).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, k)) = best else { return false };
        used[k] = true;
        let l = &ls[k];
        if f > o.at[0].0 { o.at.push((f, l.bounds)) } else { o.at.insert(0, (f, l.bounds)) }
        o.full += whole as usize;
        o.known += (l.confidence >= pn_vision::screens::SURE) as usize;
        // the longest that was read says what it is
        if whole && l.confidence >= o.sure {
            o.sure = l.confidence;
            o.text = l.text.clone();
        }
        true
    };
    for (j, (f, ls)) in lines.iter().enumerate() {
        // what it is by itself comes before what may be a part
        let mut missing: Vec<usize> = (0..open.len()).filter(|i| f - open[*i].at[open[*i].at.len() - 1].0 <= gap).collect();
        for whole in [true, false] {
            missing.retain(|i| !take(&mut open[*i], *f, ls, &mut used[j], whole));
        }
        for (k, l) in ls.iter().enumerate() {
            if !used[j][k] && is(l) {
                used[j][k] = true;
                open.push(Path { at: vec![(*f, l.bounds)], text: l.text.clone(), sure: l.confidence, full: 1, known: (l.confidence >= pn_vision::screens::SURE) as usize });
            }
        }
    }
    for o in &mut open {
        for (j, (f, ls)) in lines.iter().enumerate().rev().filter(|(_, l)| l.0 < o.at[0].0).collect::<Vec<_>>() {
            if o.at[0].0 - f > gap {
                break;
            }
            let _ = take(o, *f, ls, &mut used[j], true) || take(o, *f, ls, &mut used[j], false);
        }
    }
    open
}
fn outside(b: &Box2) -> bool {
    b.r() < 0.0 || b.x > 1.0 || b.b() < 0.0 || b.y > 1.0
}
fn grown(b: &Box2, x: f32, y: f32) -> Box2 {
    Box2::new(b.x - x, b.y - y, b.w + 2.0 * x, b.h + 2.0 * y)
}
/// Past an end of what was read: in the picture as long as it is followed with certainty (two seconds at most), then half a second with its own speed.
fn past(s: &Shot, at: &[(i64, Box2)], forward: bool, limit: i64, ctl: &Ctl) -> Result<Vec<(i64, Box2)>> {
    let fps = s.f.fps();
    let (f0, b0) = if forward { at[at.len() - 1] } else { at[0] };
    let dir = if forward { 1 } else { -1 };
    let far = ((limit - f0) * dir).max(0).min((fps * 2.0) as i64);
    if far == 0 {
        return Ok(vec![]);
    }
    let v = speed(at, forward).map(|x| x * dir as f32);
    let to = f0 + far * dir;
    let mut unsure = 0;
    let half = (fps * 0.5).ceil() as i64;
    let t = track_box(&s.f.src, b0, f0, f0.min(to), f0.max(to), s.f.view(), ctl, |x| {
        unsure = if x.status == Status::Tracked && x.confidence >= 0.6 { 0 } else { unsure + 1 };
        unsure < 3
    });
    ctl.check()?;
    let mut out = vec![];
    // from where it was seen last, and how fast it was there
    let (mut base, mut v, mut unseen) = ((f0, b0), v, 0);
    for n in 1..=far {
        let f = f0 + n * dir;
        let seen = t.as_ref().ok().filter(|_| unseen == 0).and_then(|t| t.at(f)).filter(|x| x.status == Status::Tracked && x.confidence >= 0.6);
        let k = (f - base.0).abs() as f32;
        let by_speed = moved(&base.1, [v[0] * k, v[1] * k]);
        let b = match seen {
            Some(x) => {
                let b = Box2::centered(x.bounds.center(), x.bounds.w.max(b0.w * 0.8), x.bounds.h.max(b0.h * 0.8));
                let c = [b.center()[0] - base.1.center()[0], b.center()[1] - base.1.center()[1]];
                // (a tracker that stays behind at the edge of the picture: its own speed is covered too)
                let both = if n <= half { b.union(&by_speed) } else { b };
                if k <= 1.0 {
                    v = [v[0] * 0.7 + c[0] * 0.3, v[1] * 0.7 + c[1] * 0.3];
                }
                base = (f, b);
                both
            }
            None => {
                unseen += 1;
                if unseen > half {
                    break;
                }
                let m = unseen as f32;
                grown(&by_speed, m * (0.12 * v[0].abs() + 0.01 * b0.w), m * (0.12 * v[1].abs() + 0.03 * b0.h))
            }
        };
        if outside(&grown(&b, b.w * 0.5, b.h * 0.5)) {
            break;
        }
        out.push((f, b));
    }
    Ok(out)
}
/// Every frame of the source in which it is to be covered: the readings, what lies between them, and past the ends.
pub(super) fn complete(s: &Shot, at: &[(i64, Box2)], ctl: &Ctl) -> Result<Vec<(i64, Box2)>> {
    let (first, last) = s.used();
    let gap = (s.f.fps() * 0.7) as i64;
    let mut out = vec![];
    // parts between which nothing was read for long
    let mut parts: Vec<Vec<(i64, Box2)>> = vec![];
    for x in at {
        match parts.last_mut().filter(|p| x.0 - p[p.len() - 1].0 <= gap) {
            Some(p) => p.push(*x),
            None => parts.push(vec![*x]),
        }
    }
    for (i, p) in parts.iter().enumerate() {
        let before = if i > 0 { parts[i - 1][parts[i - 1].len() - 1].0 + 1 } else { first };
        let after = parts.get(i + 1).map_or(last, |n| n[0].0 - 1);
        out.extend(past(s, p, false, before, ctl)?);
        for (j, w) in p.windows(2).enumerate() {
            out.push(w[0]);
            out.extend(between(s, p, j, ctl)?);
        }
        out.push(p[p.len() - 1]);
        out.extend(past(s, p, true, after, ctl)?);
    }
    out.sort_by_key(|x| x.0);
    // (two parts may have met: both are covered)
    let mut v: Vec<(i64, Box2)> = vec![];
    for x in out {
        match v.last_mut().filter(|y| y.0 == x.0) {
            Some(y) => y.1 = y.1.union(&x.1),
            None => v.push(x),
        }
    }
    Ok(v)
}
/// Frames between reading `j` and the next one.
fn between(s: &Shot, p: &[(i64, Box2)], j: usize, ctl: &Ctl) -> Result<Vec<(i64, Box2)>> {
    let (a, b) = (p[j], p[j + 1]);
    let n = b.0 - a.0;
    if n < 2 {
        return Ok(vec![]);
    }
    let line = |f: i64| a.1.lerp(&b.1, (f - a.0) as f32 / n as f32);
    // with the speed before it and the speed after it: whatever it does between them lies there
    let wide = |f: i64| {
        let (v, w) = (speed(&p[..=j], true), speed(&p[j + 1..], false));
        let (x, y) = ((f - a.0) as f32, (b.0 - f) as f32);
        line(f).union(&moved(&a.1, [v[0] * x, v[1] * x])).union(&moved(&b.1, [-w[0] * y, -w[1] * y]))
    };
    if n == 2 {
        return Ok(vec![(a.0 + 1, wide(a.0 + 1))]);
    }
    let t = track_box(&s.f.src, a.1, a.0, a.0, b.0, s.f.view(), ctl, |_| true);
    ctl.check()?;
    let end = t.as_ref().ok().and_then(|t| t.at(b.0)).filter(|x| x.status != Status::Lost);
    // the next reading says whether it was followed
    let off = end.map(|x| [b.1.center()[0] - x.bounds.center()[0], b.1.center()[1] - x.bounds.center()[1]]);
    let off = off.filter(|e| e[0].abs() < 0.6 * b.1.w && e[1].abs() < 0.8 * b.1.h);
    Ok((a.0 + 1..b.0)
        .map(|f| {
            let seen = t.as_ref().ok().and_then(|t| t.at(f)).filter(|x| x.status != Status::Lost);
            let b = match (seen, off) {
                (Some(x), Some(e)) => {
                    let k = (f - a.0) as f32 / n as f32;
                    let l = line(f);
                    Box2::centered([x.bounds.center()[0] + e[0] * k, x.bounds.center()[1] + e[1] * k], l.w, l.h)
                }
                (Some(x), None) => wide(f).union(&Box2::centered(x.bounds.center(), line(f).w, line(f).h)),
                _ => wide(f),
            };
            (f, b)
        })
        .collect())
}

// ------------------------------------------------------------------ judging
/// A finished picture and the same without its covers, as brightness.
pub(super) struct Pair {
    pub w: usize,
    pub h: usize,
    pub plain: Vec<f32>,
    pub shown: Vec<f32>,
}
fn spread(v: impl Iterator<Item = f32> + Clone) -> f32 {
    let n = v.clone().count().max(1) as f32;
    let m = v.clone().sum::<f32>() / n;
    (v.map(|x| (x - m) * (x - m)).sum::<f32>() / n).sqrt()
}
impl Pair {
    /// The same without what is large and soft: a page is hidden when its letters are.
    pub fn fine(&self) -> Pair {
        let high = |v: &[f32]| -> Vec<f32> {
            const R: usize = 4;
            // sums over squares
            let (w, h) = (self.w, self.h);
            let mut sum = vec![0.0f64; (w + 1) * (h + 1)];
            for y in 0..h {
                let mut row = 0.0;
                for x in 0..w {
                    row += v[y * w + x] as f64;
                    sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
                }
            }
            (0..w * h)
                .map(|k| {
                    let (x, y) = (k % w, k / w);
                    let (x0, x1, y0, y1) = (x.saturating_sub(R), (x + R + 1).min(w), y.saturating_sub(R), (y + R + 1).min(h));
                    let at = |x: usize, y: usize| sum[y * (w + 1) + x];
                    let mean = (at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)) / ((x1 - x0) * (y1 - y0)) as f64;
                    v[k] - mean as f32
                })
                .collect()
        };
        Pair { w: self.w, h: self.h, plain: high(&self.plain), shown: high(&self.shown) }
    }
}
/// What is judged: how much there is to see of it, how it looked where it was read last, how fast it is by frame.
pub(super) struct Subject<'a> {
    pub plate: bool,
    /// It is judged by what is fine in it: the pair without what is soft.
    pub fine: Option<&'a Pair>,
    pub floor: f32,
    pub look: &'a [f32],
    pub speed: [f32; 2],
}
#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    /// Nothing of it is seen: it is covered, or it is not there.
    Covered,
    Shown(Box2),
    /// It may be there, and not all of where it can be is covered.
    Unknown,
}
impl Pair {
    /// One picture. Where it was read (`seen`) its place is known; else wherever it can be, so many frames (`far`) from a reading, is covered, or it is
    /// found by how it looks, or nobody knows.
    pub fn judge(&self, x: &Subject, b: &Box2, aspect: f32, seen: bool, far: i64) -> Verdict {
        let shows = |b: &Box2| {
            if let Some(fine) = x.fine {
                // (six by four parts, of which two that show something are not chance)
                return fine.open(b, 6, 4, x.floor).1 >= 2;
            }
            let (nx, ny, least) = if x.plate { (((b.w * aspect / b.h.max(1e-4)) / 0.7).round().clamp(2.0, 24.0) as usize, 1, 1) } else { (3, 3, 2) };
            self.open(b, nx, ny, x.floor).1 >= least
        };
        let inner = |b: &Box2| if x.plate { *b } else if x.fine.is_some() { b.scaled(0.85) } else { b.scaled(0.7) };
        let mut at = *b;
        if !seen {
            let reach = [x.speed[0] * far as f32 + 0.25 * b.w, x.speed[1] * far as f32 + 0.4 * b.h];
            let (there, alike) = if x.look.is_empty() { (*b, 0.5) } else { self.seek(x.look, b, reach) };
            if alike < 0.6 {
                let around = grown(b, reach[0], reach[1]);
                let rows = |b: &Box2| (0..3).any(|k| shows(&Box2::new(b.x, b.y + b.h * k as f32 / 3.0, b.w, b.h / 3.0)));
                // (nothing like it is there: it went away)
                return if alike < 0.25 || !rows(&around) { Verdict::Covered } else { Verdict::Unknown };
            }
            at = there
        }
        if shows(&inner(&at)) { Verdict::Shown(at) } else { Verdict::Covered }
    }
    fn rect(&self, b: &Box2) -> Option<(usize, usize, usize, usize)> {
        let x = |v: f32, n: usize| (v * n as f32).round().clamp(0.0, n as f32) as usize;
        let (x0, x1, y0, y1) = (x(b.x, self.w), x(b.r(), self.w), x(b.y, self.h), x(b.b(), self.h));
        (x1 >= x0 + 2 && y1 >= y0 + 2).then_some((x0, x1, y0, y1))
    }
    /// How much there is to see in a place.
    pub fn contrast(&self, b: &Box2) -> f32 {
        self.rect(b).map_or(0.0, |(x0, x1, y0, y1)| spread((y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| self.plain[y * self.w + x])))
    }
    /// Parts of a place in which there is something to see (`floor`), and how many of them the picture still shows.
    pub fn open(&self, b: &Box2, nx: usize, ny: usize, floor: f32) -> (usize, usize) {
        let (mut all, mut open) = (0, 0);
        for j in 0..ny {
            for i in 0..nx {
                let c = Box2::new(b.x + b.w * i as f32 / nx as f32, b.y + b.h * j as f32 / ny as f32, b.w / nx as f32, b.h / ny as f32);
                let Some((x0, x1, y0, y1)) = self.rect(&c) else { continue };
                let at = || (y0..y1).flat_map(move |y| (x0..x1).map(move |x| y * self.w + x));
                let there = spread(at().map(|k| self.plain[k]));
                if there < floor {
                    continue;
                }
                all += 1;
                // what the cover changes: nothing, or much of what there is to see
                open += (spread(at().map(|k| self.shown[k] - self.plain[k])) < 0.4 * there) as usize;
            }
        }
        (all, open)
    }
    /// A small picture of a place, of itself only.
    pub fn look(&self, b: &Box2) -> Vec<f32> {
        const N: (usize, usize) = (40, 14);
        let px = |x: f32, y: f32| self.plain[((y * self.h as f32) as usize).min(self.h - 1) * self.w + ((x * self.w as f32) as usize).min(self.w - 1)];
        let inside = |x: f32, y: f32| (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y);
        let mut v: Vec<f32> = (0..N.0 * N.1)
            .map(|k| {
                let (x, y) = (b.x + b.w * ((k % N.0) as f32 + 0.5) / N.0 as f32, b.y + b.h * ((k / N.0) as f32 + 0.5) / N.1 as f32);
                if inside(x, y) { px(x, y) } else { f32::NAN }
            })
            .collect();
        let ok: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
        let m = ok.iter().sum::<f32>() / ok.len().max(1) as f32;
        v.iter_mut().for_each(|x| *x = if x.is_finite() { *x - m } else { 0.0 });
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if n > 1e-3 { v.iter_mut().for_each(|x| *x /= n) } else { v.clear() }
        v
    }
    /// Where something that looks like `was` is, near a place; how alike.
    pub fn seek(&self, was: &[f32], b: &Box2, reach: [f32; 2]) -> (Box2, f32) {
        let mut best = (*b, -1.0f32);
        for j in -4..=4 {
            for i in -12..=12 {
                let c = moved(b, [reach[0] * i as f32 / 12.0, reach[1] * j as f32 / 4.0]);
                let l = self.look(&c);
                if l.len() != was.len() {
                    continue;
                }
                let k = l.iter().zip(was).map(|(a, b)| a * b).sum::<f32>();
                if k > best.1 {
                    best = (c, k)
                }
            }
        }
        best
    }
}
/// Where a thing that a check has read by itself is to be judged: frame, place, whether it was read there, and how far from the nearest reading.
/// The fastest step between readings, by frame: how far it can be from where it is expected.
pub(super) fn fastest(at: &[(i64, Box2)]) -> [f32; 2] {
    at.windows(2).fold([0.0; 2], |v, w| {
        let n = (w[1].0 - w[0].0).max(1) as f32;
        let (a, b) = (w[0].1.center(), w[1].1.center());
        [v[0].max((b[0] - a[0]).abs() / n), v[1].max((b[1] - a[1]).abs() / n)]
    })
}
pub(super) fn to_judge(p: &Path, frames: i64, fps: f64, step: i64) -> Vec<(i64, Box2, bool, i64)> {
    let mut v = vec![];
    let half = (fps * 0.5).ceil() as i64;
    let (a, z) = (p.at[0], p.at[p.at.len() - 1]);
    for f in ((a.0 - half).max(0)..=(z.0 + half).min(frames - 1)).filter(|f| f % step == 0) {
        let k = p.at.partition_point(|x| x.0 < f);
        let x = match (k.checked_sub(1).map(|j| p.at[j]), p.at.get(k)) {
            (_, Some(n)) if n.0 == f => (f, n.1, true, 0),
            (Some(q), Some(n)) => (f, q.1.lerp(&n.1, (f - q.0) as f32 / (n.0 - q.0) as f32), false, (f - q.0).min(n.0 - f)),
            _ => (f, p.expected(f), false, if f < a.0 { a.0 - f } else { f - z.0 }),
        };
        if !outside(&x.1) {
            v.push(x)
        }
    }
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    fn line(text: &str, x: f32, w: f32) -> TextLine {
        TextLine { text: text.into(), confidence: 0.9, bounds: Box2::new(x, 0.5, w, 0.05), ..Default::default() }
    }
    /// (ai-privacy) What is read is one thing from edge to edge: parts of it belong to it, two that cross stay two, and what stands beside it is no part.
    #[test]
    fn a_thing_is_followed_with_its_own_speed() {
        let plate = |l: &TextLine| l.text.len() >= 7 && l.text.chars().any(|c| c.is_ascii_digit());
        // it comes in from the left edge and goes out on the right, 0.06 a frame; a sign stands still
        let lines: Vec<(i64, Vec<TextLine>)> = (0..20)
            .map(|f| {
                let x = -0.1 + 0.06 * f as f32;
                let mut v = vec![line("GARAGE", 0.4, 0.15)];
                match f {
                    0..=1 => v.push(line("0 TZ", 0.0, 0.2 + x - 0.0)),
                    2..=15 => v.push(line("B 7390 TZ", x, 0.2)),
                    16..=17 => v.push(line("B 73", x, 1.0 - x)),
                    _ => {}
                }
                (f, v)
            })
            .collect();
        let p = paths(25.0, &lines, plate);
        assert_eq!(p.len(), 1);
        let frames: Vec<i64> = p[0].at.iter().map(|x| x.0).collect();
        assert_eq!((p[0].text.as_str(), frames.first(), frames.last()), ("B 7390 TZ", Some(&0), Some(&17)), "{frames:?}");
        let v = speed(&p[0].at[2..14], true);
        assert!((v[0] - 0.06).abs() < 1e-3 && v[1].abs() < 1e-3, "{v:?}");
        // two that go towards each other and past each other
        let lines: Vec<(i64, Vec<TextLine>)> = (0..20).map(|f| (f, vec![line("B 7390 TZ", 0.1 + 0.03 * f as f32, 0.2), line("KX 45 21", 0.7 - 0.03 * f as f32, 0.18)])).collect();
        let p = paths(25.0, &lines, plate);
        assert_eq!((p.len(), p[0].at.len(), p[1].at.len()), (2, 20, 20));
        assert!(p[0].at.windows(2).all(|w| w[1].1.x > w[0].1.x) && p[1].at.windows(2).all(|w| w[1].1.x < w[0].1.x));
        // in which frames it is judged: a moment before it was read and after, as long as it can be in the picture
        let j = to_judge(&p[0], 25, 25.0, 1);
        assert_eq!((j[0].0, j[j.len() - 1].0, j.iter().filter(|x| x.2).count()), (0, 24, 20));
        assert!((j[24].1.x - (0.1 + 0.03 * 24.0)).abs() < 1e-3, "{:?}", j[24]);
    }
    /// A picture with a sign of eight bars at `x`, blurred by `soft` points, covered or not.
    fn pair(x: Option<f32>, soft: usize, cover: Option<(f32, f32)>) -> Pair {
        let (w, h) = (640usize, 120usize);
        let bars = |px: f32| -> f32 {
            let u = (px / w as f32 - x.unwrap_or(9.0)) / 0.25;
            if !(0.0..1.0).contains(&u) { 0.4 } else if (u * 8.0 + (u * 31.0).sin() * 0.3).fract() < 0.45 { 0.1 } else { 0.9 }
        };
        let mut plain = vec![0.4; w * h];
        for y in h / 3..2 * h / 3 {
            for i in 0..w {
                let n = 2 * soft + 1;
                plain[y * w + i] = (0..n).map(|k| bars(i as f32 + k as f32 - soft as f32)).sum::<f32>() / n as f32
            }
        }
        let mut shown = plain.clone();
        if let Some((a, b)) = cover {
            for y in 0..h {
                for i in (a * w as f32) as usize..((b * w as f32) as usize).min(w) {
                    shown[y * w + i] = 0.5
                }
            }
        }
        Pair { w, h, plain, shown }
    }
    /// (ai-privacy) A picture in which nothing was read is no pass by itself: what is there is found by how it looks, what may be there is not judged.
    #[test]
    fn a_picture_in_which_nothing_was_read_is_judged() {
        let b = Box2::new(0.3, 0.35, 0.25, 0.3);
        let was = pair(Some(0.3), 0, None);
        let look = was.look(&b);
        let x = Subject { plate: true, fine: None, floor: 0.35 * was.contrast(&b), look: &look, speed: [0.03, 0.0] };
        let judge = |p: &Pair, seen: bool| p.judge(&x, &b, 640.0 / 120.0, seen, 2);
        // read: covered, shown, shown in part, a cover beside it
        assert_eq!(judge(&pair(Some(0.3), 0, Some((0.25, 0.6))), true), Verdict::Covered);
        assert_eq!(judge(&was, true), Verdict::Shown(b));
        assert_eq!(judge(&pair(Some(0.3), 0, Some((0.25, 0.48))), true), Verdict::Shown(b));
        // not read: it is there all the same, a little further
        let Verdict::Shown(at) = judge(&pair(Some(0.33), 0, None), false) else { panic!("not found") };
        assert!((at.x - 0.33).abs() < 0.012, "{at:?}");
        assert!(matches!(judge(&pair(Some(0.33), 0, Some((0.2, 0.45))), false), Verdict::Shown(_)), "in part");
        assert_eq!(judge(&pair(Some(0.33), 0, Some((0.1, 0.9))), false), Verdict::Covered);
        // blurred until it looks like nothing that was read: nobody knows
        let p = pair(Some(0.31), 8, None);
        assert_ne!(judge(&p, false), Verdict::Covered, "{:?}", p.seek(&look, &b, [0.1, 0.1]));
        assert_eq!(judge(&pair(Some(0.31), 8, Some((0.1, 0.9))), false), Verdict::Covered);
        // it went away
        assert_eq!(judge(&pair(None, 0, None), false), Verdict::Covered);
    }
}
