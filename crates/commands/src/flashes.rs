//! Flashes and patterns that may harm viewers with photosensitive epilepsy: Rec. ITU-R BT.1702-3 (11/2023), Annex 1, guidelines 1 and 2, with its Attachment 1
//! and Annex 2. What is a saturated red, which the Recommendation leaves open, is as W3C's WCAG 2.2 has it ("general flash and red flash thresholds"). All of it
//! works on numbers alone: light of a screen in cd/m², one small picture after another.

/// Cells in which flashes are looked for, and the width of the picture in which patterns are.
pub const CELLS: (usize, usize) = (64, 36);
/// Share of the screen above which flashes count, and patterns that move or stand.
pub const AREA: f32 = 0.25;
pub const STANDING: f32 = 0.40;
/// Changes of light within one second that are still allowed: three flashes.
pub const CHANGES: u16 = 6;
/// Seconds after which a sequence counts that keeps to it, and the flashes of every second of it.
pub const LONG: f64 = 5.0;
const LONG_CHANGES: u16 = 4;
/// Light and dark pairs that are still allowed, as edges between stripes.
const EDGES: usize = 11;
/// Seconds that a pattern has to be there.
const SEEN: f64 = 0.2;

/// A difference of light that harms: 20 cd/m² where the darker one is below 160, else (HDR alone) a contrast of 1/17.
pub fn harmful(a: f32, b: f32, hdr: bool) -> bool {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    if lo < 160.0 { hi - lo >= 20.0 - 1e-3 } else { hdr && (hi - lo) / (hi + lo) > 1.0 / 17.0 + 1e-5 }
}
/// One cell of a picture: its light, its place in the CIE 1976 diagram, and whether it is a saturated red.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    pub light: f32,
    pub uv: [f32; 2],
    pub red: bool,
}
impl Cell {
    /// Of light in cd/m² of Rec.709's primaries (below 0 is outside of them).
    pub fn of(rgb: [f32; 3]) -> Cell {
        let [r, g, b] = rgb;
        let x = 0.4123908 * r + 0.3575843 * g + 0.1804808 * b;
        let y = 0.2126390 * r + 0.7151687 * g + 0.0721923 * b;
        let z = 0.0193308 * r + 0.1191948 * g + 0.9505322 * b;
        let d = x + 15.0 * y + 3.0 * z;
        // (what is nearly black has no colour)
        if y < 0.2 || d <= 0.0 {
            return Cell { light: y.max(0.0), uv: [0.1978, 0.4683], red: false };
        }
        let sum = r.max(0.0) + g.max(0.0) + b.max(0.0);
        Cell { light: y, uv: [4.0 * x / d, 9.0 * y / d], red: r >= 0.8 * sum }
    }
}
/// A picture as it is looked at.
pub struct Seen {
    pub cells: Vec<Cell>,
    /// Light of a finer picture, for patterns.
    pub w: usize,
    pub h: usize,
    pub light: Vec<f32>,
}
impl Seen {
    /// Of a picture in light of Rec.709's primaries, cd/m².
    pub fn of(w: usize, h: usize, px: &[[f32; 3]]) -> Seen {
        let (cw, ch) = CELLS;
        let mut sum = vec![([0f32; 3], 0u32); cw * ch];
        for (i, p) in px.iter().enumerate() {
            let c = &mut sum[(i / w * ch / h.max(1)).min(ch - 1) * cw + (i % w * cw / w).min(cw - 1)];
            (0..3).for_each(|k| c.0[k] += p[k]);
            c.1 += 1;
        }
        // (a picture that is smaller than the cells: those without a pixel are black and count as part of the screen; nobody makes one)
        let cells = sum.iter().map(|(s, n)| Cell::of(s.map(|v| v / (*n).max(1) as f32))).collect();
        Seen { cells, w, h, light: px.iter().map(|p| (0.2126390 * p[0] + 0.7151687 * p[1] + 0.0721923 * p[2]).max(0.0)).collect() }
    }
}
/// What was found; frames from the first one that was looked at, the end not included.
#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    pub kind: Kind,
    pub from: usize,
    pub to: usize,
    /// Flashes in the worst second (pairs of changes), or of patterns the pairs of stripes.
    pub count: f32,
    /// Largest share of the screen, 0 to 1.
    pub area: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// More than three flashes in a second on more than a quarter of the screen.
    Flash,
    /// The same to or from a saturated red, whatever the light.
    Red,
    /// No more than three in any second, but longer than five seconds.
    Long,
    /// Regular stripes.
    Pattern,
}
impl Kind {
    pub fn id(self) -> &'static str {
        ["flash", "red", "long", "pattern"][self as usize]
    }
}
/// How a cell has changed: the way it goes, and the farthest it went.
#[derive(Clone, Copy, Default)]
struct Way {
    up: i8,
    low: f32,
    high: f32,
    was: Cell,
}
/// Changes of every cell within the last second.
struct Counter {
    ring: Vec<Vec<bool>>,
    sums: Vec<u16>,
    at: usize,
}
impl Counter {
    fn new(second: usize) -> Counter {
        let n = CELLS.0 * CELLS.1;
        Counter { ring: vec![vec![false; n]; second], sums: vec![0; n], at: 0 }
    }
    /// The changes of a frame: (share of cells above what is allowed, share that goes on and on, most changes that at least a quarter of the cells has).
    fn add(&mut self, new: Vec<bool>) -> (f32, f32, u16) {
        let old = std::mem::replace(&mut self.ring[self.at], new);
        for ((s, o), n) in self.sums.iter_mut().zip(&old).zip(&self.ring[self.at]) {
            *s = *s + *n as u16 - *o as u16;
        }
        self.at = (self.at + 1) % self.ring.len();
        let n = self.sums.len() as f32;
        let share = |k: u16| self.sums.iter().filter(|s| **s >= k).count() as f32 / n;
        let mut sorted = self.sums.clone();
        let k = (sorted.len() as f32 * (1.0 - AREA)) as usize;
        let top = *sorted.select_nth_unstable(k.min(self.sums.len() - 1)).1;
        (share(CHANGES + 1), share(LONG_CHANGES), top)
    }
}
#[derive(Clone, Copy, Default)]
struct Frame {
    over: [f32; 2],
    long: f32,
    top: [u16; 2],
    /// Share of the screen with a pattern, its pairs, and how it moved to this frame.
    pattern: f32,
    pairs: f32,
    moved: Moved,
}
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Moved {
    #[default]
    Still,
    /// One way or the other, along x or y.
    By(i8, i8),
    /// Something else: it has turned round, flashed or jumped.
    Else,
}
/// Looks at pictures in their order.
pub struct Watch {
    fps: f64,
    hdr: bool,
    ways: Vec<Way>,
    light: Counter,
    red: Counter,
    frames: Vec<Frame>,
    before: Option<(Vec<f32>, usize)>,
}
impl Watch {
    pub fn new(fps: f64, hdr: bool) -> Watch {
        let second = (fps.round() as usize).max(2);
        Watch { fps, hdr, ways: vec![], light: Counter::new(second), red: Counter::new(second), frames: vec![], before: None }
    }
    pub fn add(&mut self, p: &Seen) {
        let first = self.ways.is_empty();
        if first {
            self.ways = p.cells.iter().map(|c| Way { up: 0, low: c.light, high: c.light, was: *c }).collect();
        }
        let n = p.cells.len();
        let (mask, pairs) = stripes(&p.light, p.w, p.h, self.hdr);
        let pattern = mask.iter().filter(|m| **m).count() as f32 / mask.len().max(1) as f32;
        let mut way = Moved::Still;
        if pattern > 0.1 {
            if let Some((b, _)) = self.before.as_ref().filter(|b| b.1 == p.w && b.0.len() == p.light.len()) {
                way = moved(b, &p.light, &mask, p.w, p.h);
            }
        }
        // (stripes that flow past are no flashes, whatever a place of the screen sees of them; how they flow is asked of them as a pattern)
        let flows: Vec<bool> = match way {
            Moved::By(..) => {
                let mut k = vec![(0u32, 0u32); n];
                for (i, m) in mask.iter().enumerate() {
                    let c = &mut k[(i / p.w * CELLS.1 / p.h).min(CELLS.1 - 1) * CELLS.0 + (i % p.w * CELLS.0 / p.w).min(CELLS.0 - 1)];
                    *c = (c.0 + *m as u32, c.1 + 1);
                }
                k.iter().map(|(a, b)| a * 2 > *b).collect()
            }
            _ => vec![false; n],
        };
        let (mut light, mut red) = (vec![false; n], vec![false; n]);
        for (i, (w, c)) in self.ways.iter_mut().zip(&p.cells).enumerate() {
            let l = c.light;
            (w.low, w.high) = (w.low.min(l), w.high.max(l));
            // away from the farthest that it went the other way
            if w.up <= 0 && harmful(w.low, l, self.hdr) {
                (w.up, w.high, light[i]) = (1, l, true);
            } else if w.up >= 0 && harmful(l, w.high, self.hdr) {
                (w.up, w.low, light[i]) = (-1, l, true);
            }
            let far = (c.uv[0] - w.was.uv[0]).hypot(c.uv[1] - w.was.uv[1]) > 0.2;
            if c.red == w.was.red {
                w.was = *c
            } else if far {
                (w.was, red[i]) = (*c, true)
            }
        }
        for (i, f) in flows.iter().enumerate().filter(|f| *f.1) {
            (light[i], red[i]) = (light[i] && !f, red[i] && !f);
        }
        let a = self.light.add(light);
        let b = self.red.add(red);
        let f = Frame { over: [a.0, b.0], long: a.1.max(b.1), top: [a.2, b.2], pattern, pairs: if pattern > 0.1 { pairs } else { 0.0 }, moved: way };
        self.before = Some((p.light.clone(), p.w));
        self.frames.push(f);
    }
    pub fn risks(&self) -> Vec<Risk> {
        let (v, n) = (&self.frames, self.frames.len());
        let second = (self.fps.round() as usize).max(2);
        let mut out = vec![];
        let runs = |is: &dyn Fn(usize) -> bool| -> Vec<(usize, usize)> {
            let (mut r, mut from) = (vec![], None);
            for i in 0..=n {
                match (i < n && is(i), from) {
                    (true, None) => from = Some(i),
                    (false, Some(a)) => {
                        r.push((a, i));
                        from = None
                    }
                    _ => {}
                }
            }
            r
        };
        // a second that has too many began a second ago; seconds that meet are one passage
        let seconds = |r: Vec<(usize, usize)>| -> Vec<(usize, usize)> {
            let mut o: Vec<(usize, usize)> = vec![];
            for (a, b) in r {
                let a = (a + 1).saturating_sub(second);
                match o.last_mut().filter(|l| l.1 >= a) {
                    Some(l) => l.1 = b,
                    None => o.push((a, b)),
                }
            }
            o
        };
        for (k, kind) in [Kind::Flash, Kind::Red].into_iter().enumerate() {
            for (a, b) in seconds(runs(&|i| v[i].over[k] > AREA)) {
                let most = |f: &dyn Fn(&Frame) -> f32| v[a..b].iter().map(f).fold(0.0, f32::max);
                out.push(Risk { kind, from: a, to: b, count: most(&|f| f.top[k] as f32 / 2.0), area: most(&|f| f.over[k]) });
            }
        }
        let bad: Vec<(usize, usize)> = out.iter().map(|r| (r.from, r.to)).collect();
        for (a, b) in seconds(runs(&|i| v[i].long > AREA)) {
            if (b - a) as f64 > LONG * self.fps && !bad.iter().any(|x| x.0 < b && a < x.1) {
                let most = |f: &dyn Fn(&Frame) -> f32| v[a..b].iter().map(f).fold(0.0, f32::max);
                out.push(Risk { kind: Kind::Long, from: a, to: b, count: most(&|f| f.top[0].max(f.top[1]) as f32 / 2.0), area: most(&|f| f.long) });
            }
        }
        // how a pattern moves is told by a second around it
        let shaken = |i: usize| -> Option<bool> {
            let (a, b) = (i.saturating_sub(second / 2), (i + second / 2 + 1).min(n));
            let near: Vec<Moved> = v[a..b].iter().filter(|f| f.pattern > 0.1).skip(1).map(|f| f.moved).collect();
            let moves: Vec<(i8, i8)> = near.iter().filter_map(|m| if let Moved::By(x, y) = m { Some((*x, *y)) } else { None }).collect();
            let turns = moves.windows(2).filter(|w| w[0].0 * w[1].0 < 0 || w[0].1 * w[1].1 < 0).count();
            let other = near.iter().filter(|m| **m == Moved::Else).count();
            match () {
                _ if turns > 0 || other > 1 => Some(true),
                // (it flows one way: exempt)
                _ if moves.len() * 2 > near.len() => None,
                _ => Some(false),
            }
        };
        let pattern = |i: usize| v[i].pattern > AREA && shaken(i).is_some_and(|s| s || v[i].pattern > STANDING);
        for (a, b) in runs(&pattern) {
            if (b - a) as f64 >= SEEN * self.fps {
                let most = |f: &dyn Fn(&Frame) -> f32| v[a..b].iter().map(f).fold(0.0, f32::max);
                out.push(Risk { kind: Kind::Pattern, from: a, to: b, count: most(&|f| f.pairs), area: most(&|f| f.pattern) });
            }
        }
        out.sort_by_key(|r| (r.from, r.kind));
        out
    }
}
/// Where light and dark stripes lie side by side, regularly and more than five pairs of them, along the rows or the columns (stripes that lean cross both); and
/// how many pairs at most.
fn stripes(l: &[f32], w: usize, h: usize, hdr: bool) -> (Vec<bool>, f32) {
    let mut mask = vec![false; l.len()];
    let mut pairs = 0usize;
    if w < 16 || h < 16 || l.len() < w * h {
        return (mask, 0.0);
    }
    let mut line = |from: (usize, usize), step: (i64, i64)| {
        // places of one line of pixels
        let mut at = vec![];
        let (mut x, mut y) = (from.0 as i64, from.1 as i64);
        while (0..w as i64).contains(&x) && (0..h as i64).contains(&y) {
            at.push(y as usize * w + x as usize);
            (x, y) = (x + step.0, y + step.1);
        }
        // where it goes from dark to light or back
        let mut edges: Vec<usize> = vec![];
        let (mut up, mut lo, mut hi) = (0i8, f32::MAX, f32::MIN);
        for (i, p) in at.iter().enumerate() {
            let v = l[*p];
            (lo, hi) = (lo.min(v), hi.max(v));
            if up <= 0 && harmful(lo, v, hdr) {
                (up, hi) = (1, v);
                edges.push(i)
            } else if up >= 0 && harmful(v, hi, hdr) {
                (up, lo) = (-1, v);
                edges.push(i)
            }
            if up > 0 {
                lo = hi
            } else if up < 0 {
                hi = lo
            }
            (lo, hi) = (lo.min(v), hi.max(v));
        }
        // regular ones: of so many edges in a row, each light and dark stripe together as wide as the others (to a place, which is as near as a pixel is)
        let mut run = 0usize;
        for k in 0..(edges.len() + 1).saturating_sub(EDGES) {
            let e = &edges[k..k + EDGES];
            let period = |i: usize| (e[i + 2] - e[i]) as f32;
            let n = (EDGES - 2) as f32;
            let mean = (0..EDGES - 2).map(period).sum::<f32>() / n;
            let spread = (0..EDGES - 2).map(|i| (period(i) - mean).powi(2)).sum::<f32>() / n;
            // and as light and as dark as the others
            let value = |i: usize| l[at[(e[i] + e[i + 1]) / 2]];
            let of = |odd: usize| {
                let v: Vec<f32> = (0..EDGES - 1).filter(|i| i % 2 == odd).map(value).collect();
                let m = v.iter().sum::<f32>() / v.len() as f32;
                (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt())
            };
            let (p, q) = (of(0), of(1));
            if (spread - 0.35).max(0.0).sqrt() > 0.2 * mean || p.1.max(q.1) > 0.25 * (p.0 - q.0).abs() {
                run = 0;
                continue;
            }
            run = if run == 0 { EDGES } else { run + 1 };
            let wide = (mean * 0.5) as usize + 1;
            let (a, b) = (e[0].saturating_sub(wide), (e[EDGES - 1] + wide).min(at.len()));
            at[a..b].iter().for_each(|p| mask[*p] = true);
            pairs = pairs.max(run.div_ceil(2));
        }
    };
    (0..h).for_each(|y| line((0, y), (1, 0)));
    (0..w).for_each(|x| line((x, 0), (0, 1)));
    // a line alone is no stripe: most of what is around a place has to be one too
    let r = 4usize;
    let mut sums = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sums[(y + 1) * (w + 1) + x + 1] = mask[y * w + x] as u32 + sums[y * (w + 1) + x + 1] + sums[(y + 1) * (w + 1) + x] - sums[y * (w + 1) + x];
        }
    }
    let kept = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r + 1).min(w), y.saturating_sub(r), (y + r + 1).min(h));
            let s = sums[y1 * (w + 1) + x1] + sums[y0 * (w + 1) + x0] - sums[y0 * (w + 1) + x1] - sums[y1 * (w + 1) + x0];
            mask[i] && s as usize * 10 >= (x1 - x0) * (y1 - y0) * 6
        })
        .collect();
    (kept, pairs as f32)
}
/// How what lies under a mask has moved from one picture to the next.
fn moved(a: &[f32], b: &[f32], mask: &[bool], w: usize, h: usize) -> Moved {
    let places: Vec<usize> = (0..w * h).filter(|i| mask[*i]).step_by(5).collect();
    let off = |dx: i64, dy: i64| -> f32 {
        let (mut s, mut n) = (0f32, 0u32);
        for i in &places {
            let (x, y) = ((i % w) as i64 - dx, (i / w) as i64 - dy);
            if (0..w as i64).contains(&x) && (0..h as i64).contains(&y) {
                s += (b[*i] - a[y as usize * w + x as usize]).abs();
                n += 1;
            }
        }
        s / n.max(1) as f32
    };
    let mean: f32 = places.iter().map(|i| b[*i]).sum::<f32>() / places.len().max(1) as f32;
    let contrast: f32 = places.iter().map(|i| (b[*i] - mean).abs()).sum::<f32>() / places.len().max(1) as f32;
    let still = off(0, 0);
    if still < 0.12 * contrast {
        return Moved::Still;
    }
    let (mut best, mut by) = (still, (0i64, 0i64));
    for k in 1..=6i64 {
        for (dx, dy) in [(k, 0), (-k, 0), (0, k), (0, -k)] {
            let o = off(dx, dy);
            if o < best * 0.98 {
                (best, by) = (o, (dx, dy));
            }
        }
    }
    if by == (0, 0) || best > 0.45 * contrast { Moved::Else } else { Moved::By(by.0.signum() as i8, by.1.signum() as i8) }
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 192;
    const H: usize = 108;
    /// Seconds of pictures: light of grey at a place and frame.
    fn film(fps: f64, secs: f64, hdr: bool, light: &dyn Fn(usize, usize, usize) -> f32) -> Vec<Risk> {
        coloured(fps, secs, hdr, &|x, y, f| [light(x, y, f); 3])
    }
    fn coloured(fps: f64, secs: f64, hdr: bool, light: &dyn Fn(usize, usize, usize) -> [f32; 3]) -> Vec<Risk> {
        let mut w = Watch::new(fps, hdr);
        for f in 0..(secs * fps).round() as usize {
            let px: Vec<[f32; 3]> = (0..W * H).map(|i| light(i % W, i / W, f)).collect();
            w.add(&Seen::of(W, H, &px));
        }
        w.risks()
    }
    fn kinds(r: &[Risk]) -> Vec<Kind> {
        let mut k: Vec<Kind> = r.iter().map(|x| x.kind).collect();
        k.sort();
        k.dedup();
        k
    }
    /// A square wave of so many flashes a second: light while the phase is in its first half.
    fn on(f: usize, fps: f64, hz: f64) -> bool {
        (f as f64 / fps * hz + 1e-6).fract() < 0.5
    }
    const RATES: [f64; 7] = [23.976, 24.0, 25.0, 29.97, 30.0, 50.0, 59.94];
    #[test]
    fn three_flashes_a_second_are_allowed_and_four_are_not() {
        for fps in RATES {
            for (hz, bad) in [(1.0, false), (2.0, false), (2.9, false), (3.9, true), (5.0, true), (8.0, true), (fps / 2.0, true)] {
                let r = film(fps, 3.0, false, &|_, _, f| if on(f, fps, hz) { 100.0 } else { 10.0 });
                assert_eq!(kinds(&r), if bad { vec![Kind::Flash] } else { vec![] }, "{hz} a second at {fps}: {r:?}");
                if bad {
                    assert!((r[0].count as f64 - hz).abs() <= 1.0 + hz * 0.1 && r[0].area > 0.99, "{hz} at {fps}: {r:?}");
                }
            }
            // "leading edges separated by 360 ms or more (50 Hz), 334 ms or more (60 Hz), are acceptable": the nearest whole frames
            let gap = (fps * if fps == 25.0 || fps == 50.0 { 0.36 } else { 0.334 }).ceil() as usize;
            let r = film(fps, 3.0, false, &|_, _, f| if f % gap < gap / 2 { 180.0 } else { 0.0 });
            assert_eq!(r, vec![], "edges of {gap} frames at {fps}");
        }
    }
    #[test]
    fn one_two_and_three_flashes_are_allowed() {
        for n in 1..=4usize {
            // each flash: two frames of light, two of dark, at 25 a second
            let r = film(25.0, 4.0, false, &|_, _, f| if (25..25 + 4 * n).contains(&f) && (f - 25) % 4 < 2 { 200.0 } else { 5.0 });
            assert_eq!(kinds(&r), if n > 3 { vec![Kind::Flash] } else { vec![] }, "{n}: {r:?}");
            if n == 4 {
                // it is where they are: within the second that holds them
                assert!(r[0].from >= 13 && r[0].from <= 25 && (39..=66).contains(&r[0].to), "{r:?}");
            }
        }
    }
    #[test]
    fn the_light_that_harms() {
        // a step of 19 and of 20 cd/m² where the darker one is below 160; above it SDR knows no harm, HDR a contrast of more than 1/17
        for (lo, hi, hdr, bad) in [
            (0.0, 19.8, false, false),
            (0.0, 20.2, false, true),
            (140.0, 159.5, false, false),
            (140.0, 160.5, false, true),
            (159.0, 179.5, false, true),
            (165.0, 199.0, false, false),
            (165.0, 199.0, true, true),
            (400.0, 445.0, true, false),
            (400.0, 455.0, true, true),
            (40.0, 59.0, true, false),
            (40.0, 61.0, true, true),
        ] {
            let r = film(25.0, 2.0, hdr, &|_, _, f| if on(f, 25.0, 6.25) { hi } else { lo });
            assert_eq!(kinds(&r), if bad { vec![Kind::Flash] } else { vec![] }, "{lo} and {hi}: {r:?}");
        }
        // the numbers of figure 1: no jump at 160
        assert!(harmful(160.0, 180.1, true) && !harmful(160.0, 179.9, true) && harmful(159.9, 180.0, true));
    }
    #[test]
    fn a_quarter_of_the_screen_is_allowed() {
        for (share, bad) in [(0.20f32, false), (0.24, false), (0.27, true), (0.5, true)] {
            let r = film(30.0, 2.0, false, &|x, _, f| if (x as f32) < share * W as f32 && on(f, 30.0, 5.0) { 150.0 } else { 20.0 });
            assert_eq!(kinds(&r), if bad { vec![Kind::Flash] } else { vec![] }, "{share}: {r:?}");
            // in two places that take turns as well: they are seen together
            let half = share / 2.0;
            let r = film(30.0, 2.0, false, &|x, _, f| {
                let u = x as f32 / W as f32;
                let lit = if u < half { on(f, 30.0, 5.0) } else if u > 1.0 - half { !on(f, 30.0, 5.0) } else { false };
                if lit { 150.0 } else { 20.0 }
            });
            assert_eq!(kinds(&r), if bad { vec![Kind::Flash] } else { vec![] }, "{share} in two: {r:?}");
        }
    }
    /// Light that rises and falls over some frames is a flash as much as one that jumps; light that only rises is none.
    #[test]
    fn slow_edges_and_one_way() {
        let r = film(60.0, 2.0, false, &|_, _, f| 60.0 + 50.0 * (f as f32 / 60.0 * 5.0 * std::f32::consts::TAU).sin());
        assert_eq!(kinds(&r), vec![Kind::Flash]);
        // (no two pictures of it are as much as 8 cd/m² apart)
        let r = film(60.0, 2.0, false, &|_, _, f| 40.0 + 15.0 * (f as f32 / 60.0 * 5.0 * std::f32::consts::TAU).sin());
        assert_eq!(kinds(&r), vec![Kind::Flash]);
        let r = film(30.0, 3.0, false, &|_, _, f| (f as f32 * 25.0).min(200.0) * if f > 45 { 0.5 } else { 1.0 });
        assert_eq!(r, vec![]);
        // noise of a camera, and a lamp that breathes by less than it takes
        let r = film(30.0, 3.0, false, &|x, y, f| 60.0 + ((x * 31 + y * 17 + f * 7919) % 97) as f32 / 97.0 * 15.0 + 4.0 * (f as f32).sin());
        assert_eq!(r, vec![]);
        // fast cuts between pictures that are alike, and between dark and bright ones
        let cut = |fps: f64, per: usize, far: f32| film(fps, 3.0, false, &|x, _, f| 40.0 + far * ((f / per) % 2) as f32 + x as f32 * 0.1);
        assert_eq!(cut(25.0, 3, 10.0), vec![]);
        assert_eq!(kinds(&cut(25.0, 3, 80.0)), vec![Kind::Flash]);
        assert_eq!(cut(25.0, 12, 80.0), vec![]);
    }
    #[test]
    fn red_whatever_its_light() {
        // a saturated red and a blue of the same light, 15 cd/m²: no flash of light
        let (red, blue) = ([70.5, 0.0, 0.0], [0.0, 0.0, 207.0]);
        let r = coloured(25.0, 2.0, false, &|_, _, f| if on(f, 25.0, 6.25) { red } else { blue });
        assert_eq!(kinds(&r), vec![Kind::Red], "{r:?}");
        // red and grey of the same light
        let r = coloured(25.0, 2.0, false, &|_, _, f| if on(f, 25.0, 6.25) { red } else { [15.0; 3] });
        assert_eq!(kinds(&r), vec![Kind::Red], "{r:?}");
        // three a second, a fifth of the screen, and a red that is not saturated
        let r = coloured(25.0, 3.0, false, &|_, _, f| if on(f, 25.0, 2.0) { red } else { blue });
        assert_eq!(r, vec![]);
        let r = coloured(25.0, 2.0, false, &|x, _, f| if x * 5 < W && on(f, 25.0, 6.25) { red } else { blue });
        assert_eq!(r, vec![]);
        let pale = [35.0, 9.0, 9.0];
        let r = coloured(25.0, 2.0, false, &|_, _, f| if on(f, 25.0, 6.25) { pale } else { [15.0; 3] });
        assert_eq!(r, vec![]);
        // (three quarters of it red, beside a blue that is far from it)
        let r = coloured(25.0, 2.0, false, &|_, _, f| if on(f, 25.0, 6.25) { [44.0, 8.0, 6.0] } else { blue });
        assert_eq!(r, vec![]);
        // a red that is just saturated beside one that just is not: hardly another colour
        let r = coloured(25.0, 2.0, false, &|_, _, f| if on(f, 25.0, 6.25) { [56.0, 5.0, 5.0] } else { [52.0, 7.0, 7.0] });
        assert_eq!(r, vec![]);
        // green and blue: not red
        let r = coloured(25.0, 2.0, false, &|_, _, f| if on(f, 25.0, 6.25) { [0.0, 21.0, 0.0] } else { blue });
        assert_eq!(r, vec![]);
    }
    #[test]
    fn longer_than_five_seconds() {
        for (secs, hz, bad) in [(4.0, 2.5, false), (8.0, 2.5, true), (8.0, 1.0, false)] {
            let n = (secs * 25.0) as usize;
            let r = film(25.0, 12.0, false, &|_, _, f| if (25..25 + n).contains(&f) && on(f - 25, 25.0, hz) { 120.0 } else { 10.0 });
            assert_eq!(kinds(&r), if bad { vec![Kind::Long] } else { vec![] }, "{secs} s of {hz}: {r:?}");
        }
    }
    /// Stripes of some width in a part of the screen.
    fn stripes_of(wide: usize, share: f32, lo: f32, hi: f32, shift: &dyn Fn(usize) -> i64, dir: usize) -> Vec<Risk> {
        film(25.0, 2.0, false, &|x, y, f| {
            if x as f32 >= share * W as f32 {
                return 30.0;
            }
            let at = match dir {
                0 => x as i64,
                1 => y as i64,
                2 => (x + y) as i64,
                _ => x as i64 + 2000 - y as i64,
            } + 1000 * wide as i64 + shift(f);
            if (at / wide as i64) % 2 == 0 { lo } else { hi }
        })
    }
    #[test]
    fn patterns_that_stand() {
        let still = |_: usize| 0i64;
        for dir in 0..4 {
            let r = stripes_of(5, 1.0, 10.0, 100.0, &still, dir);
            assert_eq!(kinds(&r), vec![Kind::Pattern], "direction {dir}: {r:?}");
            assert!(r[0].count > 5.0 && r[0].area > 0.8, "{r:?}");
        }
        // too little of the screen, too faint, too few pairs (five), too dark a difference
        for (wide, share, lo, hi, bad) in [(5, 0.36, 10.0, 100.0, false), (5, 0.48, 10.0, 100.0, true), (5, 1.0, 40.0, 58.0, false), (5, 1.0, 40.0, 62.0, true), (19, 1.0, 10.0, 100.0, false), (15, 1.0, 10.0, 100.0, true)] {
            let r = stripes_of(wide, share, lo, hi, &still, 0);
            assert_eq!(kinds(&r), if bad { vec![Kind::Pattern] } else { vec![] }, "{wide} {share} {lo} {hi}: {r:?}");
        }
        // rows of dots, and rings
        let r = film(25.0, 1.0, false, &|x, y, _| if (x % 12).abs_diff(6).pow(2) + (y % 12).abs_diff(6).pow(2) < 16 { 120.0 } else { 15.0 });
        assert_eq!(kinds(&r), vec![Kind::Pattern], "dots {r:?}");
        let r = film(25.0, 1.0, false, &|x, y, _| if ((x as f32 - 96.0).hypot(y as f32 - 54.0) / 5.0) as usize % 2 == 0 { 120.0 } else { 15.0 });
        assert_eq!(kinds(&r), vec![Kind::Pattern], "rings {r:?}");
    }
    #[test]
    fn patterns_that_move() {
        // a third of the screen: allowed when it stands or flows one way, not when it swings, flashes or turns into its opposite
        let third = |shift: &dyn Fn(usize) -> i64| stripes_of(6, 0.34, 10.0, 100.0, shift, 0);
        assert_eq!(third(&|_| 0), vec![]);
        assert_eq!(third(&|f| f as i64), vec![]);
        assert_eq!(third(&|f| -2 * f as i64), vec![]);
        assert_eq!(kinds(&third(&|f| if f / 4 % 2 == 0 { (f % 4) as i64 } else { 4 - (f % 4) as i64 })), vec![Kind::Pattern]);
        assert!(kinds(&third(&|f| if f / 3 % 2 == 0 { 0 } else { 6 })).contains(&Kind::Pattern));
        // all of the screen that flows one way is exempt
        assert_eq!(stripes_of(6, 1.0, 10.0, 100.0, &|f| f as i64, 0), vec![]);
    }
    /// What pictures have in them is no pattern: a landscape of many sizes, grain, a page of text, leaves, a fence of five posts, a chart of steps.
    #[test]
    fn pictures_are_no_patterns() {
        let noise = |x: usize, y: usize, k: usize| ((x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ k.wrapping_mul(2147483647)).wrapping_mul(1274126177) >> 8 & 0xffff) as f32 / 65535.0;
        let smooth = |x: f32, y: f32, k: usize| {
            let (i, j) = (x.floor() as usize, y.floor() as usize);
            let (u, v) = (x.fract(), y.fract());
            let at = |a, b| noise(i + a, j + b, k);
            (at(0, 0) * (1.0 - u) + at(1, 0) * u) * (1.0 - v) + (at(0, 1) * (1.0 - u) + at(1, 1) * u) * v
        };
        let many = |x: usize, y: usize| (0..5).map(|o| smooth(x as f32 / 32.0 * (1 << o) as f32, y as f32 / 32.0 * (1 << o) as f32, o) / (1.2f32).powi(o as i32)).sum::<f32>() * 45.0;
        assert_eq!(film(25.0, 1.0, false, &|x, y, _| many(x, y)), vec![]);
        assert_eq!(film(25.0, 1.0, false, &|x, y, _| 120.0 * noise(x, y, 3)), vec![]);
        assert_eq!(film(25.0, 1.0, false, &|x, y, _| if y % 14 < 8 && noise(x / 3, y / 3, 9) > 0.45 { 10.0 } else { 150.0 }), vec![]);
        assert_eq!(film(25.0, 1.0, false, &|x, y, _| 150.0 * smooth(x as f32 / 4.0, y as f32 / 4.0, 4)), vec![]);
        assert_eq!(film(25.0, 1.0, false, &|x, _, _| if x % 38 < 8 { 120.0 } else { 20.0 }), vec![]);
        assert_eq!(film(25.0, 1.0, false, &|x, _, _| (x / 12) as f32 * 12.0), vec![]);
    }
}
