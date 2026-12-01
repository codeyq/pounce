//! Puts several recordings of one event on a common clock: every recording is aligned with the one that overlaps most, what that one did not
//! hear is tried against the others, and a second way to the same place checks the first (how far the two disagree is the evidence).
use super::sync::{Features, MonoSource, SyncOpts, SyncResult, align_known, features_of};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Place {
    /// Second of the common clock (that of the reference) at which it begins.
    pub at: f64,
    /// Its seconds per second of the common clock.
    pub speed: f64,
    pub confidence: f32,
    /// The recording it was aligned with (itself: the reference).
    pub with: usize,
    pub overlap: f64,
    pub matched: usize,
    pub examined: usize,
    pub residual_ms: f32,
    pub drift_ppm: f64,
    /// How far another way to the same place disagrees, in ms, and over which recording.
    pub check: Option<(f32, usize)>,
}
impl Place {
    fn reference(i: usize) -> Place {
        Place { at: 0.0, speed: 1.0, confidence: 1.0, with: i, overlap: 0.0, matched: 0, examined: 0, residual_ms: 0.0, drift_ppm: 0.0, check: None }
    }
    /// Second of the recording at a second of the common clock.
    pub fn local(&self, t: f64) -> f64 {
        (t - self.at) * self.speed
    }
    /// Second of the common clock at a second of the recording.
    pub fn common(&self, s: f64) -> f64 {
        self.at + s / self.speed
    }
    /// The place of what `r` aligned with this one.
    fn through(&self, with: usize, r: &SyncResult, rate: f64) -> Place {
        let k = 1.0 + r.drift_ppm * 1e-6;
        Place {
            at: self.common(r.offset / rate),
            speed: self.speed / k,
            confidence: r.confidence.min(self.confidence),
            with,
            overlap: r.overlap,
            matched: r.matched,
            examined: r.examined,
            residual_ms: r.residual_ms,
            drift_ppm: r.drift_ppm,
            check: None,
        }
    }
}
/// Where each recording lies; None: nothing in it matches (confidence below `least`). `reference` None = the longest one.
/// Progress 0..1; `stop` ends it early with what was found.
pub fn align_group(
    list: &[&dyn MonoSource],
    rate: u32,
    reference: Option<usize>,
    o: &SyncOpts,
    least: f32,
    progress: &(dyn Fn(f64) + Sync),
    stop: &(dyn Fn() -> bool + Sync),
) -> (usize, Vec<Option<Place>>) {
    let n = list.len();
    if n == 0 {
        return (0, vec![]);
    }
    let first = reference.filter(|r| *r < n).unwrap_or_else(|| (0..n).max_by_key(|i| (list[*i].frames(), std::cmp::Reverse(*i))).unwrap_or(0));
    let feats: Vec<Features> = list
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let f = if stop() { Features::default() } else { features_of(*s, rate) };
            progress(0.4 * (i + 1) as f64 / n as f64);
            f
        })
        .collect();
    let pair = |a: usize, b: usize| if stop() { None } else { align_known(list[a], list[b], &feats[a], &feats[b], rate, o) };
    let mut out: Vec<Option<Place>> = vec![None; n];
    out[first] = Some(Place::reference(first));
    let mut tried = vec![vec![false; n]; n];
    let mut done = 0;
    // recordings placed last are tried against what is left, the surest first
    loop {
        let jobs: Vec<(usize, usize)> = (0..n)
            .filter(|b| out[*b].is_none())
            .flat_map(|b| (0..n).filter(|a| out[*a].is_some()).map(move |a| (a, b)).collect::<Vec<_>>())
            .filter(|(a, b)| !tried[*a][*b])
            .collect();
        if jobs.is_empty() || stop() {
            break;
        }
        // one of the placed for each: they overlap most
        let mut now: Vec<(usize, usize)> = vec![];
        for j in jobs {
            match now.iter_mut().find(|x| x.1 == j.1) {
                None => now.push(j),
                Some(x) if list[j.0].frames() > list[x.0].frames() => *x = j,
                _ => {}
            }
        }
        let found: Vec<(usize, usize, Option<SyncResult>)> = now.par_iter().map(|(a, b)| (*a, *b, pair(*a, *b))).collect();
        for (a, b, r) in found {
            tried[a][b] = true;
            if let (Some(r), Some(p)) = (r.filter(|r| r.confidence >= least), out[a]) {
                out[b] = Some(p.through(a, &r, rate as f64));
                done += 1;
            }
        }
        progress(0.4 + 0.4 * (done + 1) as f64 / n as f64);
    }
    // another way to the same place: over the placed recording that overlaps it most besides the one it was aligned with
    let span = |i: usize, p: &Place| (p.at, p.common(list[i].frames() as f64 / rate as f64));
    let checks: Vec<(usize, usize)> = (0..n)
        .filter_map(|b| {
            let p = out[b].as_ref().filter(|p| p.with != b)?;
            let (s, e) = span(b, p);
            let over = |a: usize| out[a].as_ref().map_or(0.0, |q| span(a, q).1.min(e) - span(a, q).0.max(s));
            let a = (0..n).filter(|a| *a != b && *a != p.with && out[*a].as_ref().is_some_and(|q| q.with != b)).max_by(|x, y| over(*x).total_cmp(&over(*y)))?;
            (over(a) >= o.min_overlap.max(5.0)).then_some((a, b))
        })
        .collect();
    let seconds: Vec<(usize, usize, Option<SyncResult>)> = checks.par_iter().map(|(a, b)| (*a, *b, pair(*a, *b))).collect();
    for (a, b, r) in seconds {
        let (Some(r), Some(q)) = (r.filter(|r| r.confidence >= least), out[a]) else { continue };
        let other = q.through(a, &r, rate as f64);
        if let Some(p) = &mut out[b] {
            // in the middle of what it recorded
            let m = list[b].frames() as f64 / rate as f64 * 0.5;
            let e = ((p.common(m) - other.common(m)) * 1e3).abs() as f32;
            p.check = Some((e, a));
            if e > 2.0 {
                p.confidence = p.confidence.min(0.45);
            }
        }
    }
    progress(1.0);
    (first, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::biquad::{Biquad, rbj};
    use crate::dsp::math::Rng;
    const RATE: usize = 16000;
    /// Bursts of changing colour, not periodic.
    fn scene(secs: usize, seed: u64) -> Vec<f32> {
        let mut r = Rng(seed);
        let mut x = vec![0.0f32; secs * RATE];
        let mut at = 0;
        while at < x.len() {
            let len = 1500 + (r.unit() * 5000.0) as usize;
            let mut b = Biquad::new(rbj::bandpass(RATE as f64, 250.0 + r.unit() * 3000.0, 1.0 + r.unit() * 5.0));
            let g = if r.unit() < 0.25 { 0.0 } else { 0.1 + 0.4 * r.unit() };
            for i in 0..len.min(x.len() - at) {
                let w = (std::f64::consts::PI * i as f64 / len as f64).sin();
                x[at + i] = (b.tick1(r.gauss() as f64 * 0.5) * g * w) as f32;
            }
            at += len;
        }
        x
    }
    fn part(x: &[f32], from: f64, secs: f64) -> Vec<f32> {
        let a = (from * RATE as f64) as usize;
        x[a..a + (secs * RATE as f64) as usize].to_vec()
    }
    #[test]
    fn recordings_that_never_met_are_joined_by_one_that_met_both() {
        let x = scene(200, 4);
        // a: 0..80, b: 70..150, c: 140..200, d: somewhere else; a and c share nothing
        let list = [part(&x, 0.0, 80.0), part(&x, 70.0, 80.0), part(&x, 140.0, 60.0), scene(50, 77)];
        let refs: Vec<&dyn MonoSource> = list.iter().map(|v| v as &dyn MonoSource).collect();
        let (first, p) = align_group(&refs, RATE as u32, Some(0), &SyncOpts::default(), 0.5, &|_| {}, &|| false);
        assert_eq!(first, 0);
        assert!((p[1].unwrap().at - 70.0).abs() < 1e-4 && p[1].unwrap().with == 0);
        assert!((p[2].unwrap().at - 140.0).abs() < 1e-4 && p[2].unwrap().with == 1, "{:?}", p[2]);
        assert!(p[3].is_none());
        // a second way to the same place says how sure that is
        let list = [part(&x, 0.0, 120.0), part(&x, 20.0, 90.0), part(&x, 35.0, 80.0)];
        let refs: Vec<&dyn MonoSource> = list.iter().map(|v| v as &dyn MonoSource).collect();
        let (_, p) = align_group(&refs, RATE as u32, None, &SyncOpts::default(), 0.5, &|_| {}, &|| false);
        for (i, want) in [(1, 20.0), (2, 35.0)] {
            let q = p[i].unwrap();
            assert!((q.at - want).abs() < 1e-4 && q.check.is_some_and(|c| c.0 < 0.1), "{q:?}");
        }
        // stopped at once: nothing is claimed
        let (_, p) = align_group(&refs, RATE as u32, None, &SyncOpts::default(), 0.5, &|_| {}, &|| true);
        assert!(p.iter().flatten().count() <= 1);
    }
    /// An hour of two recorders at 48 kHz.
    #[test]
    #[ignore = "timing"]
    fn an_hour_takes_seconds() {
        let x: Vec<f32> = scene(1200, 5).iter().flat_map(|v| [*v; 9]).collect();
        let a = x[..48000 * 3500].to_vec();
        let b = x[48000 * 60..48000 * 3500].to_vec();
        let t = std::time::Instant::now();
        let refs: [&dyn MonoSource; 2] = [&a, &b];
        let (_, p) = align_group(&refs, 48000, Some(0), &SyncOpts::default(), 0.5, &|_| {}, &|| false);
        println!("sync of two recordings of 58 min at 48 kHz: {:.1} s, {:?}", t.elapsed().as_secs_f64(), p[1].map(|p| p.at));
        assert!((p[1].unwrap().at - 60.0).abs() < 1e-3);
    }
}
