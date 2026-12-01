//! Presentation index: display order, durations, frame rate and VFR detection.
use crate::*;

/// Exact v / scale seconds in flicks with a fast path for the common timescales.
pub(crate) struct Scale { mul: i64, scale: i64 }
impl Scale {
    pub fn new(scale: i64) -> Self { let scale = scale.max(1); Scale { mul: if FLICKS % scale == 0 { FLICKS / scale } else { 0 }, scale } }
    #[inline]
    pub fn time(&self, v: i64) -> Time {
        match self.mul {
            0 => match v.checked_mul(FLICKS) {
                Some(p) => Time((p.unsigned_abs() + self.scale as u64 / 2).wrapping_div(self.scale as u64) as i64 * p.signum()),
                None => Time::from_scale(v, self.scale),
            },
            m => Time(v.saturating_mul(m)),
        }
    }
}
/// Presentation index of a video track. Times are on the media clock (they include `Track::start`, which is 0 for the first video track).
pub fn frame_index(t: &Track) -> FrameIndex {
    let s = &t.samples;
    let sc = Scale::new(t.timescale);
    let mut o = FrameIndex::default();
    // presented samples only, in display order (the sort is adaptive: display order is nearly decode order)
    let limit = if t.duration > Time::ZERO { t.duration.0 } else { i64::MAX };
    let mut ord: Vec<(i64, u32)> = Vec::with_capacity(s.len());
    let mut sorted = true;
    for (i, x) in s.iter().enumerate() {
        if x.pts >= 0 && x.size > 0 && sc.time(x.pts).0.saturating_add(16) < limit {
            sorted &= ord.last().is_none_or(|l| l.0 <= x.pts);
            ord.push((x.pts, i as u32));
        }
    }
    if !sorted {
        ord.sort();
    }
    // duplicated timestamps: the last one in decode order is shown
    ord.dedup_by(|b, a| {
        if a.0 == b.0 {
            a.1 = b.1;
            true
        } else {
            false
        }
    });
    o.syncs = s.iter().enumerate().filter(|(_, x)| x.sync).map(|(i, _)| i as u32).collect();
    o.intra_only = !s.is_empty() && o.syncs.len() == s.len();
    if let Some(from) = t.open_gop {
        let mut key = from as usize;
        for (i, x) in s.iter().enumerate().skip(key) {
            if x.sync {
                key = i;
            } else if x.pts < s[key].pts && x.pts >= 0 {
                o.leading.push(i as u32);
            }
        }
    }
    let n = ord.len();
    let Some(&(_, last)) = ord.last() else { return o };
    o.frames.reserve_exact(n);
    for i in 0..n {
        let p = sc.time(ord[i].0);
        let e = if i + 1 < n { sc.time(ord[i + 1].0) } else { Time((p + sc.time(s[last as usize].dur.max(1) as i64)).0.min(limit)) };
        o.frames.push((ord[i].1, p + t.start, e - p));
    }
    o.duration = o.frames[n - 1].1 + o.frames[n - 1].2 - t.start;
    rate(&mut o, &ord, t, s);
    o
}
/// Frame rate, VFR flag and, for constant cadences with rounded timestamps, the exact frame grid.
fn rate(o: &mut FrameIndex, ord: &[(i64, u32)], t: &Track, s: &[Sample]) {
    let n = ord.len();
    let ts = t.timescale.max(1);
    // last frame duration only matters for single-frame tracks
    if n < 2 {
        let d = s[ord[0].1 as usize].dur as i64;
        o.rate = t.nominal_rate.or_else(|| exact(ts, d)).or_else(|| (d > 0).then(|| FrameRate::from_f64(ts as f64 / d as f64)).flatten()).unwrap_or(FrameRate::new(25, 1));
        return;
    }
    let (p0, span) = (ord[0].0, ord[n - 1].0 - ord[0].0);
    let k = (n - 1) as i64;
    let d0 = ord[1].0 - p0;
    let tick = 1f64;
    // a coarse clock hides the true rate of very short clips (17 ms is 59.94 or 60 fps): those go through the grid test below
    let coarse = t.nominal_rate.is_some_and(|r| (r.fps() * d0 as f64 / ts as f64 - 1.).abs() > 2e-4 && (r.fps() * d0 as f64 / ts as f64 - 1.).abs() < 1. / d0.max(1) as f64);
    if ord.windows(2).all(|w| w[1].0 - w[0].0 == d0) && (!coarse || n == 2) {
        o.rate = t.nominal_rate.filter(|r| (r.fps() * d0 as f64 / ts as f64 - 1.).abs() < 0.04 && n == 2).or_else(|| exact(ts, d0)).unwrap_or_default();
        return;
    }
    // grid test: timestamps rounded to the timescale stay within about one tick of a constant cadence
    let period = span as f64 / k as f64;
    let tol = (1.01 * tick).max(period * 0.02);
    // largest deviation from the cadence p, up to a constant offset
    let dev = |p: f64| {
        let (lo, hi) = ord.iter().enumerate().fold((f64::MAX, f64::MIN), |(lo, hi), (i, x)| { let e = (x.0 - p0) as f64 - i as f64 * p; (lo.min(e), hi.max(e)) });
        (hi - lo) / 2.
    };
    let fits = |r: FrameRate| dev(ts as f64 * r.den as f64 / r.num as f64) <= tol;
    let fps = ts as f64 / period;
    let cfr = dev(period) <= tol;
    if cfr {
        // prefer what the container says, then standard rates, if they match every timestamp
        let cands = [t.nominal_rate, snap(fps, 0.0015 + 2. * tick / span.max(1) as f64), FrameRate::from_f64(fps)];
        if let Some(r) = cands.into_iter().flatten().find(|r| fits(*r)) {
            o.rate = r;
            regularize(o, r, t.start);
        } else {
            o.rate = FrameRate::from_f64(fps).unwrap_or_default();
        }
        return;
    }
    o.vfr = true;
    // a constant cadence with a few dropped or late frames keeps its nominal rate
    let mut hist: BTreeMap<i64, u32> = BTreeMap::new();
    for w in ord.windows(2) {
        *hist.entry(w[1].0 - w[0].0).or_default() += 1;
    }
    let best = hist.iter().max_by_key(|x| x.1).map_or(0, |x| *x.0);
    // rounding spreads one cadence over neighbouring tick counts
    let (count, sum) = hist.range(best - 1..=best + 1).fold((0u64, 0i64), |a, x| (a.0 + *x.1 as u64, a.1.saturating_add(x.0.saturating_mul(*x.1 as i64))));
    if best > 0 && count as f64 > 0.6 * k as f64 {
        let mean = sum as f64 / count as f64;
        let r = if hist.get(&best).is_some_and(|c| *c as u64 == count) { exact(ts, best) } else { snap(ts as f64 / mean, 0.004) };
        if let Some(r) = t.nominal_rate.or(r) {
            o.rate = r;
            return;
        }
    }
    o.rate = snap(fps, 0.0).unwrap_or_default();
}
/// Rounded timestamps of a constant cadence become exact multiples of the frame duration, so that frame n starts exactly at n / rate.
fn regularize(o: &mut FrameIndex, r: FrameRate, start: Time) {
    let n = o.frames.len() as i64;
    for (i, f) in o.frames.iter_mut().enumerate() {
        let i = i as i64;
        (f.1, f.2) = (start + r.from_frame(i), r.from_frame(i + 1) - r.from_frame(i));
    }
    o.duration = r.from_frame(n);
}
/// ts / d as a reduced frame rate, snapped to the nearest standard rate.
fn exact(ts: i64, d: i64) -> Option<FrameRate> {
    if d <= 0 {
        return None;
    }
    let g = codec::gcd(ts as u64, d as u64).max(1) as i64;
    let (n, q) = (ts / g, d / g);
    let f = FrameRate::from_f64(ts as f64 / d as f64)?;
    if f.num as i64 * q == n * f.den as i64 {
        return Some(f);
    }
    // keep odd but exact rates; snap rounded ones (e.g. 2997/100)
    if q <= 1001 && n < i32::MAX as i64 && ((f.fps() * q as f64 - n as f64) / n as f64).abs() > 1e-5 { Some(FrameRate::new(n as i32, q as i32)) } else { Some(f) }
}
fn snap(fps: f64, rel_err: f64) -> Option<FrameRate> {
    const STD: [(i32, i32); 12] = [(24, 1), (24000, 1001), (25, 1), (30, 1), (30000, 1001), (48, 1), (50, 1), (60, 1), (60000, 1001), (100, 1), (120, 1), (120000, 1001)];
    let best = STD.iter().map(|&(n, d)| FrameRate::new(n, d)).min_by(|a, b| (a.fps() - fps).abs().total_cmp(&(b.fps() - fps).abs()))?;
    if (best.fps() / fps - 1.0).abs() <= rel_err.clamp(0.0002, 0.004) { Some(best) } else { FrameRate::from_f64(fps) }
}
