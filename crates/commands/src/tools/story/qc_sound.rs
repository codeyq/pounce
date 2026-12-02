//! The sound of a file against what it was to sound like, sample by sample: every channel by itself, in windows of 50 ms (out-verify).
use super::*;
use pn_engine::export::MixSource;

/// Windows a second.
const WINDOWS: i64 = 20;
/// About so many samples a second are looked for in the other sound, and the longest offset that is looked for, seconds.
const FINE: i64 = 4000;
const LAG: f64 = 0.5;
/// Level below which nothing is judged (-60 dBFS), and in what a coder made (-50).
const FLOOR: [f32; 2] = [1e-3, 3.2e-3];
/// Decibels by which a window may be louder or softer.
pub(super) const LEVEL: [f32; 2] = [0.7, 1.5];
/// How alike a window has to be, of 1.
const ALIKE: [f32; 2] = [0.9, 0.7];
/// The least difference of a sample that is one (-54 dBFS), and in what a coder made (-26).
pub(super) const PEAK: [f32; 2] = [0.002, 0.05];
/// How far a difference stands out of what is different around it: one sample out of 2400 that are the same has 49.
const CREST: [f32; 2] = [15.0, 20.0];

pub(super) type Make<'a> = dyn Fn() -> Result<Box<dyn MixSource>> + 'a;
/// A sound, how many samples of it there are, and at which one it begins.
pub(super) struct Tape<'a> {
    pub make: &'a Make<'a>,
    pub from: i64,
    pub n: i64,
}
/// A sound that is read from its beginning on: a mix is another one when it begins somewhere else.
struct Reel {
    mix: Box<dyn MixSource>,
    at: i64,
}
impl Tape<'_> {
    fn reel(&self) -> Result<Reel> {
        Ok(Reel { mix: (self.make)()?, at: self.from })
    }
}
impl Reel {
    fn next(&mut self, out: &mut [f32]) -> Result<()> {
        self.mix.render(self.at, out)?;
        self.at += out.len() as i64 / 2;
        Ok(())
    }
    fn skip(&mut self, n: i64) -> Result<()> {
        let mut b = vec![0f32; 2 << 14];
        let mut left = n;
        while left > 0 {
            let k = left.min(1 << 14);
            self.next(&mut b[..k as usize * 2])?;
            left -= k
        }
        Ok(())
    }
}
/// A stretch in which a channel is another one than it should be.
pub(super) struct Off {
    /// Seconds of the file, and how long it is so.
    pub at: f64,
    pub secs: f64,
    /// None: of both.
    pub channel: Option<usize>,
    pub what: &'static str,
    /// How much: decibels, or the peak of the difference.
    pub by: f32,
    /// What the two channels are called.
    pub names: [&'static str; 2],
}
pub(super) struct Same {
    /// How much later the file sounds, seconds. None: there is nothing to tell it by.
    pub late: Option<f64>,
    /// How alike they are then, from -1 to 1.
    pub alike: f32,
    pub windows: usize,
    /// Windows in which nothing is heard in either.
    pub silent: usize,
    pub off: Vec<Off>,
}
/// Both channels at about `FINE`.
#[derive(Default)]
struct Slow {
    v: [Vec<f32>; 2],
    sum: [f32; 2],
    n: i64,
}
impl Slow {
    fn of(t: &Tape, every: i64, told: &dyn Fn(f64) -> bool) -> Result<Slow> {
        let (mut s, mut r, mut left) = (Slow::default(), t.reel()?, t.n);
        let mut b = vec![0f32; 2 << 15];
        while left > 0 {
            ensure!(told(1.0 - left as f64 / t.n.max(1) as f64), "cancelled");
            let k = left.min(1 << 15);
            r.next(&mut b[..k as usize * 2])?;
            for f in b[..k as usize * 2].as_chunks::<2>().0 {
                s.sum[0] += f[0];
                s.sum[1] += f[1];
                s.n += 1;
                if s.n == every {
                    for c in 0..2 {
                        s.v[c].push(s.sum[c] / every as f32)
                    }
                    (s.sum, s.n) = ([0.0; 2], 0)
                }
            }
            left -= k
        }
        Ok(s)
    }
    /// 0: both channels together, 1: left, 2: right.
    fn channel(&self, k: usize) -> std::borrow::Cow<'_, [f32]> {
        match k {
            0 => self.v[0].iter().zip(&self.v[1]).map(|(a, b)| (a + b) * 0.5).collect::<Vec<_>>().into(),
            k => (&self.v[k - 1][..]).into(),
        }
    }
}
/// Where one sound lies in the other: the offset, how alike they are there (below 0: the other way round), and by which part it is told.
#[derive(Copy, Clone)]
struct Found {
    lag: i64,
    alike: f32,
    from: usize,
    len: usize,
}
/// The sums of x y and of y y: sixteen at a time, as a processor does it.
fn products(x: &[f32], y: &[f32]) -> (f32, f32) {
    let (mut xy, mut yy) = ([0f32; 16], [0f32; 16]);
    let ((p, pr), (q, qr)) = (x.as_chunks::<16>(), y.as_chunks::<16>());
    for (a, b) in p.iter().zip(q) {
        for i in 0..16 {
            xy[i] += a[i] * b[i];
            yy[i] += b[i] * b[i]
        }
    }
    let rest = pr.iter().zip(qr).fold((0f32, 1e-12f32), |(s, t), (a, b)| (s + a * b, t + b * b));
    (xy.iter().sum::<f32>() + rest.0, yy.iter().sum::<f32>() + rest.1)
}
fn find(file: &[f32], own: &[f32], fine: f64) -> Option<Found> {
    let n = file.len().min(own.len());
    // the loudest eight seconds of three parts of it; what is short is looked for nearer
    let most = ((LAG * fine) as usize).min(n / 4);
    let len = ((fine * 8.0) as usize).min(n.saturating_sub(2 * most));
    if len < (fine / 20.0) as usize {
        return None;
    }
    let energy = |a: usize| own[a..a + len].iter().map(|v| v * v).sum::<f32>();
    let (lo, hi) = (most, n - most - len);
    let parts: Vec<usize> = (0..3).filter_map(|k| {
        let (x, y) = (lo + (hi - lo) * k / 3, lo + (hi - lo) * (k + 1) / 3);
        (x..=y).step_by((fine as usize / 2).max(1)).max_by(|a, b| energy(*a).total_cmp(&energy(*b)))
    }).collect();
    let mut best: Option<Found> = None;
    for a in parts {
        let e = energy(a);
        if e / len as f32 <= 1e-8 {
            continue;
        }
        let at = |lag: i64| -> f32 {
            let b = (a as i64 + lag) as usize;
            let (xy, yy) = products(&own[a..a + len], &file[b..b + len]);
            xy / (e * yy).sqrt()
        };
        // a lag at a time, every one: a tone is alike at many, the nearest of them is meant
        let all: Vec<(i64, f32)> = (-(most as i64)..=most as i64).map(|l| (l, at(l))).collect();
        let top = all.iter().map(|x| x.1.abs()).fold(0.0, f32::max);
        let l = *all.iter().filter(|x| x.1.abs() >= top - 1e-4).min_by_key(|x| x.0.abs())?;
        if best.is_none_or(|b| l.1.abs() > b.alike.abs()) {
            best = Some(Found { lag: l.0, alike: l.1, from: a, len })
        }
    }
    best
}
/// The offset to one sample: `near` is the one that is about right.
fn sharpen(own: &Tape, file: &Tape, pair: (usize, usize), near: i64, reach: i64, from: i64, rate: u32) -> Result<i64> {
    let n = (rate as i64 / 2).min(own.n - from).min(file.n - from - near - reach);
    if n < 64 || from + near - reach < 0 {
        return Ok(near);
    }
    // (what a mix still rings from before is no matter here)
    let read = |t: &Tape, a: i64, n: i64| -> Result<Vec<f32>> {
        let mut r = Reel { at: t.from + a, ..t.reel()? };
        let mut b = vec![0f32; n as usize * 2];
        r.next(&mut b)?;
        Ok(b)
    };
    let of = |v: Vec<f32>, k: usize| -> Vec<f32> { v.as_chunks::<2>().0.iter().map(|f| if k == 0 { (f[0] + f[1]) * 0.5 } else { f[k - 1] }).collect() };
    let x = of(read(own, from, n)?, pair.0);
    let y = of(read(file, from + near - reach, n + 2 * reach)?, pair.1);
    let all: Vec<(i64, f32)> = (0..=2 * reach).map(|l| {
        let y = &y[l as usize..][..x.len()];
        let (xy, yy) = products(&x, y);
        (l - reach, xy.abs() / yy.sqrt())
    }).collect();
    let top = all.iter().map(|x| x.1).fold(0.0, f32::max);
    // (of those that are as good the one nearest to no offset at all)
    Ok(all.iter().filter(|x| x.1 >= top * (1.0 - 1e-6)).map(|x| near + x.0).min_by_key(|l| l.abs()).unwrap_or(near))
}
/// Numbers of one window, of each channel.
#[derive(Copy, Clone, Default)]
struct Win {
    own: [f32; 2],
    file: [f32; 2],
    /// Alike, over what a coder leaves alone, and the levels of that.
    alike: [f32; 2],
    slow: [[f32; 2]; 2],
    /// Peak and level of the difference; level of the difference with the channels exchanged.
    peak: [f32; 2],
    diff: [f32; 2],
    crossed: [f32; 2],
    /// Samples in a row in which the file is silent and the other is not.
    gap: [u32; 2],
}
fn window(own: &[[f32; 2]], file: &[[f32; 2]], every: usize) -> Win {
    let mut w = Win::default();
    let n = own.len().max(1) as f32;
    for c in 0..2 {
        let (mut oo, mut ff, mut dd, mut xx, mut peak) = (0f32, 0f32, 0f32, 0f32, 0f32);
        let (mut run, mut heard, mut gap) = (0u32, 0f32, 0u32);
        for (o, f) in own.iter().zip(file) {
            let d = f[c] - o[c];
            let x = f[c] - o[1 - c];
            oo += o[c] * o[c];
            ff += f[c] * f[c];
            dd += d * d;
            xx += x * x;
            peak = peak.max(d.abs());
            if f[c].abs() < 1.0 / 16384.0 {
                run += 1;
                heard += o[c] * o[c];
                if heard > run as f32 * FLOOR[0] * FLOOR[0] {
                    gap = gap.max(run)
                }
            } else {
                (run, heard) = (0, 0.0)
            }
        }
        (w.own[c], w.file[c]) = ((oo / n).sqrt(), (ff / n).sqrt());
        (w.diff[c], w.crossed[c], w.peak[c], w.gap[c]) = ((dd / n).sqrt(), (xx / n).sqrt(), peak, gap);
        let (mut so, mut sf, mut xy, mut k) = (0f32, 0f32, 0f32, 0f32);
        for (o, f) in own.chunks_exact(every).zip(file.chunks_exact(every)) {
            let (o, f) = (o.iter().map(|v| v[c]).sum::<f32>() / every as f32, f.iter().map(|v| v[c]).sum::<f32>() / every as f32);
            so += o * o;
            sf += f * f;
            xy += o * f;
            k += 1.0
        }
        w.slow[c] = [(so / k.max(1.0)).sqrt(), (sf / k.max(1.0)).sqrt()];
        w.alike[c] = xy / (so * sf).sqrt().max(1e-12);
    }
    w
}
fn db(a: f32, b: f32) -> f32 {
    20.0 * (a.max(1e-9) / b.max(1e-9)).log10()
}
/// What is wrong with window `i` of all of them: of which channel, what, and how much.
fn wrong(all: &[Win], i: usize, coded: bool, one: bool, usual: &[f32; 2]) -> Vec<(Option<usize>, &'static str, f32)> {
    let w = &all[i];
    let k = coded as usize;
    let floor = FLOOR[k];
    // a coder spreads what is loud over what lies beside it
    let beside = |c: usize, f: fn(&Win) -> [f32; 2]| all[i.saturating_sub(1)..(i + 2).min(all.len())].iter().map(|x| f(x)[c]).fold(0.0, f32::max);
    let (straight, crossed) = (w.diff[0].hypot(w.diff[1]), w.crossed[0].hypot(w.crossed[1]));
    if !one && straight > 0.3 * floor && crossed < 0.3 * straight && w.own[0].max(w.own[1]) >= floor {
        return vec![(None, "exchanged", db(w.diff[0].max(w.diff[1]), w.own[0].max(w.own[1])))];
    }
    (0..if one { 1 } else { 2 }).filter_map(|c| {
        let (own, file) = (w.own[c], w.file[c]);
        let (near, loud) = (beside(c, |x| x.own), floor.max(if coded { 0.03 * beside(c, |x| x.own) } else { 0.0 }));
        let pop = w.peak[c] > PEAK[k].max(8.0 * usual[c]) && w.peak[c] > CREST[k] * w.diff[c];
        let gap = !coded && w.gap[c] >= 48;
        let hit = if own >= floor && file < 0.1 * own {
            Some(("gone", db(file, own)))
        } else if file >= floor && file > 10.0 * if coded { near } else { own } && !pop {
            Some(("more", db(file, own)))
        } else if pop {
            Some(("pop", w.peak[c]))
        } else if own.max(file) < loud {
            None
        } else {
            let slow = w.slow[c][0] >= loud;
            let d = if slow { db(w.slow[c][1], w.slow[c][0]) } else { db(file, own) };
            if slow && w.alike[c] < -0.5 {
                Some(("turned", w.alike[c]))
            } else if gap {
                Some(("gap", w.gap[c] as f32))
            } else if slow && w.alike[c] < ALIKE[k] {
                Some(("other", w.alike[c]))
            } else if d.abs() > if slow { LEVEL[k] } else { LEVEL[k].max(3.0 * k as f32) } {
                Some(("level", d))
            } else if !coded && w.peak[c] > PEAK[0].max(8.0 * usual[c]) {
                Some(("differs", w.peak[c]))
            } else {
                None
            }
        };
        hit.map(|(what, by)| (Some(c), what, by))
    }).collect()
}
/// Two channels of a main output of more than two, of what a render writes or of a file (from the place that a channel has there), as a sound of two.
enum Many {
    Mix(Box<dyn MixSource>),
    /// The sound of a file, where each channel of the main output stands in it, and the sample at which it begins.
    File(Arc<dyn pn_media::AudioAsset>, Vec<usize>, i64),
}
struct Pair {
    of: Many,
    channels: usize,
    pair: usize,
    buf: Vec<f32>,
}
impl MixSource for Pair {
    fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        let (n, frames) = (self.channels, out.len() / 2);
        self.buf.resize(frames * n, 0.0);
        let at = match &mut self.of {
            Many::Mix(m) => {
                m.render_bed(start, &mut self.buf)?;
                [2 * self.pair, 2 * self.pair + 1]
            }
            Many::File(a, places, begins) => {
                let start = start - *begins;
                a.wait_ready((start + frames as i64).clamp(0, a.frames()))?;
                a.read(start, &mut self.buf);
                [places[2 * self.pair], places[2 * self.pair + 1]]
            }
        };
        for (o, f) in out.as_chunks_mut::<2>().0.iter_mut().zip(self.buf.chunks_exact(n)) {
            *o = [f[at[0]], f[at[1]]]
        }
        Ok(())
    }
}
/// The same for a main output of more than two channels: pair by pair, all of them at one offset.
#[allow(clippy::too_many_arguments)]
pub(super) fn compare_bed(
    f: ChannelFormat,
    own: &dyn Fn() -> Result<Box<dyn MixSource>>,
    (from, n): (i64, i64),
    file: &Arc<dyn pn_media::AudioAsset>,
    (begins, len): (i64, i64),
    rate: u32,
    coded: bool,
    told: &dyn Fn(f64) -> bool,
) -> Result<Vec<Same>> {
    let channels = f.channels();
    let order = pn_audio::bed::wav_order(f).0;
    let places: Vec<usize> = (0..channels).map(|c| order.iter().position(|x| *x == c).unwrap_or(c)).collect();
    let names = pn_audio::bed::names(f);
    let all = f.pairs();
    let one = |k: usize, lag: Option<i64>, told: &dyn Fn(f64) -> bool| -> Result<Same> {
        let mine = || Ok(Box::new(Pair { of: Many::Mix(own()?), channels, pair: k, buf: vec![] }) as Box<dyn MixSource>);
        let its = || Ok(Box::new(Pair { of: Many::File(file.clone(), places.clone(), begins), channels, pair: k, buf: vec![] }) as Box<dyn MixSource>);
        let mut s = compare_at(&Tape { make: &mine, from, n }, &Tape { make: &its, from: 0, n: len }, rate, false, coded, lag, told)?;
        s.off.iter_mut().for_each(|o| o.names = [names[2 * k], names[2 * k + 1]]);
        Ok(s)
    };
    // where all of it lies is told by a pair that is like itself
    let (mut lag, mut out) = (None, vec![]);
    for k in 0..all {
        let s = one(k, None, &|t| told((k as f64 + t) / (2 * all) as f64))?;
        if let Some(l) = s.late.filter(|_| s.alike.abs() > 0.8) {
            lag = Some((l * rate as f64).round() as i64);
            break;
        }
    }
    let lag = lag.unwrap_or(0);
    for k in 0..all {
        out.push(one(k, Some(lag), &|t| told(0.5 + (k as f64 + t) / (2 * all) as f64))?)
    }
    Ok(out)
}
/// `one`: the file has one channel, both together. `coded`: a coder that leaves something out has made it.
pub(super) fn compare(own: &Tape, file: &Tape, rate: u32, one: bool, coded: bool, told: &dyn Fn(f64) -> bool) -> Result<Same> {
    compare_at(own, file, rate, one, coded, None, told)
}
/// `given`: the offset is known.
#[allow(clippy::too_many_arguments)]
fn compare_at(own: &Tape, file: &Tape, rate: u32, one: bool, coded: bool, given: Option<i64>, told: &dyn Fn(f64) -> bool) -> Result<Same> {
    let every = (rate as i64 / FINE).max(1);
    let fine = rate as f64 / every as f64;
    let (x, y) = (Slow::of(own, every, &|t| told(t * 0.2))?, Slow::of(file, every, &|t| told(0.2 + t * 0.2))?);
    // both channels together; where those say nothing (one is the other way round, they are exchanged) each by itself
    let mut best: Option<((usize, usize), Found)> = None;
    for pair in [(0, 0), (1, 1), (2, 2), (1, 2), (2, 1)] {
        if best.is_some_and(|b| b.1.alike.abs() > 0.8) || one && pair != (0, 0) {
            break;
        }
        if let Some(f) = find(&y.channel(pair.1), &x.channel(pair.0), fine)
            && best.is_none_or(|b| f.alike.abs() > b.1.alike.abs() + 1e-3)
        {
            best = Some((pair, f))
        }
    }
    drop((x, y));
    let lag = match &best {
        _ if given.is_some() => given.unwrap_or(0),
        Some((pair, f)) if f.alike.abs() > 0.3 => sharpen(own, file, *pair, f.lag * every, every * 4, (f.from + f.len / 2) as i64 * every, rate)?,
        _ => 0,
    };
    let w = rate as i64 / WINDOWS;
    // what both have: a sound that ends early has its own checks
    let (a, b) = (0.max(-lag), own.n.min(file.n - lag));
    let mut out = Same { late: best.map(|_| lag as f64 / rate as f64), alike: best.map_or(0.0, |b| b.1.alike), windows: 0, silent: 0, off: vec![] };
    if b - a < w {
        return Ok(out);
    }
    let (mut p, mut q) = (own.reel()?, file.reel()?);
    p.skip(a)?;
    q.skip(a + lag)?;
    let (mut all, mut u, mut v) = (vec![], vec![0f32; w as usize * 2], vec![0f32; w as usize * 2]);
    // (the end that is shorter than a window is one with what lies before it)
    let count = (b - a) / w;
    let rest = ((b - a) % w) as usize;
    let mut step = |u: &mut [f32], v: &mut [f32]| -> Result<()> {
        p.next(u)?;
        q.next(v)?;
        if one {
            u.as_chunks_mut::<2>().0.iter_mut().chain(v.as_chunks_mut::<2>().0).for_each(|f| *f = [(f[0] + f[1]) * 0.5; 2])
        }
        // (a file that holds no more than full scale)
        u.iter_mut().chain(v.iter_mut()).for_each(|x| *x = x.clamp(-1.0, 1.0));
        Ok(())
    };
    let box_of = (rate as usize / 8000).max(1);
    for i in 0..count {
        ensure!(told(0.4 + 0.6 * i as f64 / count as f64), "cancelled");
        step(&mut u, &mut v)?;
        all.push(window(u.as_chunks().0, v.as_chunks().0, box_of));
    }
    if rest > 0 {
        let (mut x, mut y) = (vec![0f32; rest * 2], vec![0f32; rest * 2]);
        step(&mut x, &mut y)?;
        u.extend_from_slice(&x);
        v.extend_from_slice(&y);
        all.push(window(&u[rest * 2..].as_chunks().0[..], v[rest * 2..].as_chunks().0, box_of));
    }
    // how far apart they are where nothing is wrong
    let usual = [0, 1].map(|c| {
        let mut v: Vec<f32> = all.iter().map(|w| w.peak[c]).collect();
        let mid = v.len() / 2;
        *v.select_nth_unstable_by(mid, f32::total_cmp).1
    });
    out.windows = all.len();
    out.silent = all.iter().filter(|x| x.own.iter().chain(&x.file).all(|l| *l < FLOOR[coded as usize])).count();
    let secs = w as f64 / rate as f64;
    for i in 0..all.len() {
        let at = if i as i64 == count { (b + lag - w) as f64 / rate as f64 } else { (a + lag + i as i64 * w) as f64 / rate as f64 };
        for (channel, what, by) in wrong(&all, i, coded, one, &usual) {
            match out.off.iter_mut().rev().take(4).find(|o| (o.channel, o.what) == (channel, what) && at - (o.at + o.secs) < secs * 0.5) {
                Some(o) => {
                    o.secs = at + secs - o.at;
                    if by.abs() > o.by.abs() {
                        o.by = by
                    }
                }
                None => out.off.push(Off { at, secs, channel, what, by, names: ["left", "right"] }),
            }
        }
    }
    Ok(out)
}
impl Off {
    pub fn text(&self, one: bool) -> String {
        let of = match self.channel {
            _ if one => "the sound".to_string(),
            Some(c) => self.names[c].to_string(),
            None => self.names.join(" and "),
        };
        let long = format!("{:.2} s", self.secs);
        match self.what {
            "exchanged" => format!("{of} are exchanged for {long}"),
            "gone" => format!("{of} is silent for {long}"),
            "more" => format!("{of} sounds where nothing should be, for {long}"),
            "turned" => format!("{of} is the other way round for {long}"),
            "gap" => format!("{of} has a gap of {:.0} samples", self.by),
            "pop" => format!("{of} has a pop of {:.3}", self.by),
            "level" => format!("{of} is {:+.1} dB for {long}", self.by),
            "other" => format!("{of} is something else for {long} (alike by {:.2})", self.by),
            _ => format!("{of} differs by {:.3} for {long}", self.by),
        }
    }
    pub fn json(&self, one: bool) -> Value {
        let r = |x: f64| (x * 1e4).round() / 1e4;
        let mut o = json!({"at": r(self.at), "seconds": r(self.secs), "what": self.what, "by": r(self.by as f64), "text": self.text(one)});
        if let (false, Some(c)) = (one, self.channel) {
            o["channel"] = json!(self.names[c])
        }
        o
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Samples(Arc<Vec<f32>>);
    impl MixSource for Samples {
        fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
            for (i, o) in out.iter_mut().enumerate() {
                *o = self.0.get((start * 2) as usize + i).copied().unwrap_or(0.0)
            }
            Ok(())
        }
    }
    const R: u32 = 48000;
    /// Two channels of noise that is a little alike, louder and softer, four seconds.
    fn music(seed: u32) -> Vec<f32> {
        let mut s = seed | 1;
        let mut low = [0f32; 2];
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as f32 / u32::MAX as f32 - 0.5
        };
        (0..R as usize * 4).flat_map(|i| {
            let (a, b, m) = (next(), next(), next());
            let env = 0.4 + 0.3 * (i as f32 / R as f32 * 5.0).sin();
            for (l, x) in low.iter_mut().zip([a + m, b + m]) {
                *l += (x - *l) * 0.3
            }
            low.map(|l| l * env)
        }).collect()
    }
    fn same(own: &[f32], file: &[f32], one: bool, coded: bool) -> Same {
        let (a, b) = (Arc::new(own.to_vec()), Arc::new(file.to_vec()));
        let (x, y) = (|| Ok(Box::new(Samples(a.clone())) as Box<dyn MixSource>), || Ok(Box::new(Samples(b.clone())) as Box<dyn MixSource>));
        compare(&Tape { make: &x, from: 0, n: own.len() as i64 / 2 }, &Tape { make: &y, from: 0, n: file.len() as i64 / 2 }, R, one, coded, &|_| true).unwrap()
    }
    fn kinds(s: &Same) -> Vec<(&'static str, Option<usize>)> {
        let mut v: Vec<_> = s.off.iter().map(|o| (o.what, o.channel)).collect();
        v.sort();
        v.dedup();
        v
    }
    /// Every kind of fault alone, as what it is, in its channel, at its place; the same sound has none.
    #[test]
    fn faults_are_told_by_channel_and_place() {
        let own = music(5);
        let s = same(&own, &own, false, false);
        assert!(s.off.is_empty() && s.late == Some(0.0) && s.alike > 0.999 && s.windows == 80 && s.silent == 0);
        let at = |t: f64| (t * R as f64) as usize * 2;
        let with = |f: &dyn Fn(&mut Vec<f32>)| {
            let mut v = own.clone();
            f(&mut v);
            v
        };
        let (a, b) = (at(1.5), at(1.6));
        type Case<'a> = (&'a str, Option<usize>, Vec<f32>);
        let cases: Vec<Case> = vec![
            ("exchanged", None, with(&|v| v[a..b].as_chunks_mut::<2>().0.iter_mut().for_each(|f| f.swap(0, 1)))),
            ("gone", Some(0), with(&|v| v[a..b].iter_mut().step_by(2).for_each(|x| *x = 0.0))),
            ("gone", Some(1), with(&|v| v[a..b].iter_mut().skip(1).step_by(2).for_each(|x| *x = 0.0))),
            ("turned", Some(1), with(&|v| v[a..b].iter_mut().skip(1).step_by(2).for_each(|x| *x = -*x))),
            ("level", Some(0), with(&|v| v[a..b].iter_mut().step_by(2).for_each(|x| *x *= 0.9))),
            ("other", Some(1), with(&|v| v[a..b].iter_mut().zip(&music(9)).skip(1).step_by(2).for_each(|(x, y)| *x = *y))),
            ("pop", Some(0), with(&|v| v[at(1.52)] += 0.2)),
            ("pop", Some(1), with(&|v| v[at(1.52) + 1] += 0.02)),
            ("gap", Some(0), with(&|v| v[at(1.52)..at(1.53)].iter_mut().step_by(2).for_each(|x| *x = 0.0))),
            ("differs", Some(1), with(&|v| v[a..b].iter_mut().skip(1).step_by(2).for_each(|x| *x *= 0.97))),
        ];
        for (what, channel, file) in &cases {
            let s = same(&own, file, false, false);
            assert_eq!(kinds(&s), [(*what, *channel)], "{what}: {:?}", s.off.iter().map(|o| (o.at, o.text(false))).collect::<Vec<_>>());
            let o = &s.off[0];
            assert!((1.49..1.56).contains(&o.at) && s.off.len() == 1, "{what}: {} ({})", o.at, s.off.len());
        }
        // how long, how much
        let long = same(&own, &cases[1].2, false, false);
        assert!((long.off[0].secs - 0.1).abs() < 1e-6, "{}", long.off[0].secs);
        let soft = same(&own, &cases[4].2, false, false);
        assert!((soft.off[0].by + 0.915).abs() < 0.02, "{}", soft.off[0].by);
        // where nothing should be heard something is
        let mut quiet = own.clone();
        quiet[a..b].fill(0.0);
        assert_eq!(kinds(&same(&quiet, &own, false, false)), [("more", Some(0)), ("more", Some(1))]);
        // of one channel it is one
        let mid: Vec<f32> = own.as_chunks::<2>().0.iter().flat_map(|f| [(f[0] + f[1]) * 0.5; 2]).collect();
        let s = same(&own, &mid, true, false);
        assert!(s.off.is_empty() && s.late == Some(0.0));
        assert_eq!(kinds(&same(&own, &mid, false, false)).len(), 2, "two channels were to be");
    }
    /// Wherever the file lies, also by a part of a millisecond, it is compared sample with sample; the first and the last are.
    #[test]
    fn what_is_late_is_compared_in_its_place() {
        let own = music(7);
        for by in [1i64, 37, 2400, 19201] {
            let n = by as usize * 2;
            let late: Vec<f32> = vec![0.0; n].into_iter().chain(own[..own.len() - n].iter().copied()).collect();
            let s = same(&own, &late, false, false);
            assert!((s.late.unwrap() * R as f64 - by as f64).abs() < 1e-6 && s.off.is_empty(), "{by}: {:?}", s.late);
            // (a difference of a hundredth is one only beside samples that are the same; its place is that of the file)
            let mut pop = late.clone();
            pop[R as usize * 2 * 2 + n] += 0.02;
            let s = same(&own, &pop, false, false);
            assert_eq!(kinds(&s), [("pop", Some(0))], "{by}");
            assert!((s.off[0].at - 2.0 - by as f64 / R as f64).abs() < 0.051 && s.off.len() == 1, "{by}: {}", s.off[0].at);
            let early: Vec<f32> = own[n..].iter().copied().chain(vec![0.0; n]).collect();
            let s = same(&own, &early, false, false);
            assert!((s.late.unwrap() * R as f64 + by as f64).abs() < 1e-6 && s.off.is_empty(), "{by}: {:?}", s.late);
        }
        // all of it the other way round, one channel of two that are the same, all of it exchanged: where it lies is seen all the same
        let turned: Vec<f32> = own.iter().map(|v| -v).collect();
        let s = same(&own, &turned, false, false);
        assert!(s.late == Some(0.0) && s.alike < -0.9 && kinds(&s) == [("turned", Some(0)), ("turned", Some(1))]);
        let mid: Vec<f32> = own.as_chunks::<2>().0.iter().flat_map(|f| [f[0]; 2]).collect();
        let half: Vec<f32> = mid.as_chunks::<2>().0.iter().flat_map(|f| [f[0], -f[1]]).collect();
        let s = same(&mid, &half, false, false);
        assert!(s.late == Some(0.0) && kinds(&s) == [("turned", Some(1))], "{:?} {:?}", s.late, kinds(&s));
        let crossed: Vec<f32> = own.as_chunks::<2>().0.iter().flat_map(|f| [f[1], f[0]]).collect();
        let s = same(&own, &crossed, false, false);
        assert!(s.late == Some(0.0) && s.off.len() == 1 && kinds(&s) == [("exchanged", None)] && (s.off[0].secs - 4.0).abs() < 1e-6);
        // the last samples, and half a second in all
        for n in [R as usize * 2 / 2, own.len() - 34] {
            let x = &own[..n];
            let mut y = x.to_vec();
            y[n - 2] += 0.3;
            let s = same(x, &y, false, false);
            assert_eq!(kinds(&s), [("pop", Some(0))], "{n}");
        }
        // silence is no sound
        let z = vec![0.0; own.len()];
        let s = same(&z, &z, false, false);
        assert!(s.late.is_none() && s.off.is_empty() && s.silent == s.windows && s.windows == 80);
        assert_eq!(kinds(&same(&z, &own, false, false)), [("more", Some(0)), ("more", Some(1))]);
        assert_eq!(kinds(&same(&own, &z, false, false)), [("gone", Some(0)), ("gone", Some(1))]);
    }
    /// What a coder leaves out (the top of the band, a little noise, a spread before what is loud) is none; what is wrong is told beside it.
    #[test]
    fn what_a_coder_does_is_taken() {
        let own = music(11);
        let noise = music(77);
        let mut low = [0f32; 2];
        let coded: Vec<f32> = own.as_chunks::<2>().0.iter().zip(noise.as_chunks::<2>().0).flat_map(|(f, n)| {
            let mut o = [0f32; 2];
            for c in 0..2 {
                low[c] += (f[c] - low[c]) * 0.85;
                o[c] = low[c] + n[c] * 0.04;
            }
            o
        }).collect();
        let s = same(&own, &coded, false, true);
        assert!(s.off.is_empty(), "{:?}", s.off.iter().map(|o| (o.at, o.text(false))).collect::<Vec<_>>());
        let at = |t: f64| (t * R as f64) as usize * 2;
        let (a, b) = (at(1.5), at(1.6));
        for (what, channel, f) in [
            ("exchanged", None, &(|v: &mut [f32]| v[a..b].as_chunks_mut::<2>().0.iter_mut().for_each(|f| f.swap(0, 1))) as &dyn Fn(&mut [f32])),
            ("gone", Some(0), &|v| v[a..b].iter_mut().step_by(2).for_each(|x| *x = 0.0)),
            ("level", Some(1), &|v| v[a..b].iter_mut().skip(1).step_by(2).for_each(|x| *x *= 0.75)),
            ("turned", Some(0), &|v| v[a..b].iter_mut().step_by(2).for_each(|x| *x = -*x)),
            ("pop", Some(0), &|v| v[at(1.52)] += 0.5),
        ] {
            let mut v = coded.clone();
            f(&mut v);
            let s = same(&own, &v, false, true);
            assert_eq!(kinds(&s), [(what, channel)], "{:?}", s.off.iter().map(|o| (o.at, o.text(false))).collect::<Vec<_>>());
        }
    }
}
