//! Re-cuts music to another length: seams only at beats, only where the music before and behind them sounds alike, the beginning and the
//! ending stay.
use super::rhythm::{BeatGrid, beats};
use crate::dsp::fft::RealFft;
use crate::dsp::math::{hann, log2_fast};
use rayon::prelude::*;

/// A stretch of the song that is played, in samples.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Piece {
    pub from: i64,
    pub to: i64,
}
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Recut {
    pub pieces: Vec<Piece>,
    /// Length of all pieces together.
    pub len: i64,
    /// Speed at which the pieces have exactly the length that was asked for; 1 = none. (Within 1.5 % of 1 nobody hears it, up to 4 % so that the end stays.)
    pub speed: f64,
    /// Samples to take off the end, with a fade, when the song cannot be brought to the length with its end: the last resort.
    pub cut: i64,
    /// 0 (inaudible) .. 1 of the worst seam.
    pub roughness: f32,
    pub bpm: f64,
}
/// Speed changes up to this are not heard as such.
pub const LARGEST_SPEED: f64 = 0.015;
/// Up to this they are better than losing the last sound of the song.
pub const WIDEST_SPEED: f64 = 0.04;
const BANDS: usize = 36;
/// Average log spectrum of a beat (shape) and its level.
pub(crate) struct Feature {
    v: [f32; BANDS],
    level: f32,
}
pub(crate) fn features(x: &[f32], rate: u32, at: &[i64]) -> Vec<Feature> {
    let n = 4096 * (rate as usize).div_ceil(50000).next_power_of_two();
    let mel = |hz: f64| 1127.0 * (1.0 + hz / 700.0).ln();
    let (lo, hi) = (mel(40.0), mel(10000f64.min(rate as f64 * 0.45)));
    let band: Vec<usize> = (0..=n / 2).map(|k| ((mel(k as f64 * rate as f64 / n as f64) - lo) / (hi - lo) * BANDS as f64).floor()).map(|b| if b >= 0.0 && b < BANDS as f64 { b as usize } else { usize::MAX }).collect();
    let win: Vec<f32> = (0..n).map(|i| hann(i, n) as f32).collect();
    (0..at.len().saturating_sub(1))
        .into_par_iter()
        .map(|i| {
            let (a, b) = (at[i], at[i + 1]);
            let mut fft = RealFft::<f32>::new(n);
            let (mut re, mut im, mut buf) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1], vec![0.0; n]);
            let mut e = [0.0f32; BANDS];
            let hops = (((b - a) as usize).div_ceil(n / 2)).clamp(1, 16);
            for h in 0..hops {
                let s = a + (b - a) * h as i64 / hops as i64;
                for (k, v) in buf.iter_mut().enumerate() {
                    *v = usize::try_from(s + k as i64).ok().and_then(|p| x.get(p)).copied().unwrap_or(0.0) * win[k];
                }
                fft.forward(&buf, &mut re, &mut im);
                for k in 1..=n / 2 {
                    if band[k] != usize::MAX {
                        e[band[k]] += (re[k] * re[k] + im[k] * im[k]) / (n as f32 * n as f32);
                    }
                }
            }
            let level = log2_fast(1e-9 + e.iter().sum::<f32>());
            let mut v = e.map(|x| log2_fast(1e-9 + x));
            let mean = v.iter().sum::<f32>() / BANDS as f32;
            v.iter_mut().for_each(|x| *x -= mean);
            Feature { v, level }
        })
        .collect()
}
pub(crate) fn distance(a: &Feature, b: &Feature) -> f32 {
    let d = a.v.iter().zip(&b.v).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / BANDS as f32;
    (d.sqrt() / 4.0 + (a.level - b.level).abs() / 10.0).min(2.0)
}
/// Beats in one stretch, at least.
const SHORTEST: usize = 8;
/// Candidate seams per beat.
const JUMPS: usize = 6;

/// Cuts a song (mono) to `target` samples. `other` = 0 for the best way, 1, 2, ... for others. None: there is no beat in it, or the length
/// cannot be reached.
pub fn recut(x: &[f32], rate: u32, target: i64, other: usize) -> Option<Recut> {
    let g = beats(x, rate)?;
    recut_on(x, rate, &g, target, other)
}
pub fn recut_on(x: &[f32], rate: u32, g: &BeatGrid, target: i64, other: usize) -> Option<Recut> {
    let len = x.len() as i64;
    let m = g.bar.iter().copied().max().map_or(4, |b| b as usize + 1);
    // marks: the beginning, every beat, the end
    let there = |b: i64| b > rate as i64 / 20 && b < len - rate as i64 / 20;
    let mut at: Vec<i64> = vec![0];
    at.extend(g.beats.iter().copied().filter(|b| there(*b)));
    at.push(len);
    let n = at.len() - 1;
    if n < 2 * SHORTEST || target < rate as i64 {
        return None;
    }
    let f = features(x, rate, &at);
    // beat number in its bar, for marks that are beats
    let places: Vec<u8> = std::iter::once(0).chain(g.beats.iter().zip(&g.bar).filter(|b| there(*b.0)).map(|b| *b.1)).chain([0]).collect();
    let bar = |i: usize| places[i];
    // the cost of going on at j where i would have come: they and what is around them sound alike
    let seam = |i: usize, j: usize| -> f32 {
        let near = |a: usize, b: usize| distance(&f[a.min(n - 1)], &f[b.min(n - 1)]);
        let d = 0.35 * near(i, j) + 0.35 * near(i - 1, j - 1) + 0.15 * near(i + 1, j + 1) + 0.15 * near(i.saturating_sub(2), j.saturating_sub(2));
        // (half a bar apart in a bar of four is less of a stumble than any other place)
        d + match (bar(i) == bar(j), m == 4 && bar(i).abs_diff(bar(j)) == 2) {
            (true, _) => 0.0,
            (_, true) => 0.35,
            _ => 0.8,
        }
    };
    let jumps: Vec<Vec<(usize, f32)>> = (0..=n)
        .into_par_iter()
        .map(|i| {
            if i < 2 || i + 2 > n {
                return vec![];
            }
            let mut v: Vec<(usize, f32)> = (2..n - 1).filter(|j| j.abs_diff(i) >= 4).map(|j| (j, seam(i, j))).collect();
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            v.truncate(JUMPS);
            v
        })
        .collect();
    // every jump changes the length by at[i] - at[j]; jumps are chained by a search over (place, beats since the last seam, length so far)
    let quantum = (rate as i64 / 20).max(1);
    let slack = ((target as f64 * WIDEST_SPEED) as i64).max(rate as i64 / 2);
    // how far from the length it is, as a cost; None where the end could not be kept nor taken off
    let goal = |total: i64| -> Option<f32> {
        let d = (total as f64 / target as f64 - 1.0).abs();
        if d <= LARGEST_SPEED {
            Some((10.0 * d) as f32)
        } else if d <= WIDEST_SPEED {
            Some((0.15 + (d - LARGEST_SPEED) * 12.0) as f32)
        } else {
            let cut = total - target;
            (cut > 0 && cut < rate as i64 * 4).then(|| 3.0 + cut as f32 / (rate as f32 * 4.0))
        }
    };
    #[derive(Clone)]
    struct State {
        pieces: Vec<(usize, usize)>,
        start: usize,
        total: i64,
        cost: f32,
        worst: f32,
    }
    let mut beam = vec![State { pieces: vec![], start: 0, total: 0, cost: 0.0, worst: 0.0 }];
    let mut done: Vec<State> = vec![];
    let finish = |s: &State, done: &mut Vec<State>| {
        let mut e = s.clone();
        e.pieces.push((s.start, n));
        e.total += len - at[s.start];
        if let Some(c) = goal(e.total) {
            e.cost += c;
            done.push(e);
        }
    };
    // one seam alone, wherever it is: what whole bars do not reach, half a bar may (and the end of the song stays)
    let mut alone: Vec<State> = (SHORTEST..n - 1)
        .into_par_iter()
        .flat_map_iter(|i| (2..n - 1).filter(move |j| j.abs_diff(i) >= 4).map(move |j| (i, j)))
        .filter_map(|(i, j)| {
            let total = at[i] + len - at[j];
            if (total as f64 / target as f64 - 1.0).abs() > WIDEST_SPEED {
                return None;
            }
            let c = seam(i, j);
            Some(State { pieces: vec![(0, i), (j, n)], start: j, total, cost: 0.12 + c + goal(total)?, worst: c })
        })
        .collect();
    alone.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    alone.truncate(400);
    done.append(&mut alone);
    for _ in 0..12 {
        let mut next: Vec<State> = vec![];
        for s in &beam {
            finish(s, &mut done);
            for i in s.start + SHORTEST..n - 1 {
                for (j, c) in &jumps[i] {
                    let total = s.total + at[i] - at[s.start];
                    if total > target + slack {
                        break;
                    }
                    let mut t = s.clone();
                    t.pieces.push((s.start, i));
                    (t.start, t.total) = (*j, total);
                    t.cost += 0.12 + c;
                    t.worst = t.worst.max(*c);
                    next.push(t);
                }
            }
        }
        // the best of every (place, length); then the best of all
        next.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        let mut seen = std::collections::HashSet::new();
        next.retain(|s| seen.insert((s.start, s.total / quantum)));
        next.truncate(4000);
        if next.is_empty() {
            break;
        }
        beam = next;
        if done.len() > 200 {
            break;
        }
    }
    done.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    // other ways differ in where they are cut
    let mut ways: Vec<(Vec<(usize, usize)>, Recut)> = vec![];
    for s in done {
        let differs = ways.iter().all(|w| w.0.len() != s.pieces.len() || w.0.iter().zip(&s.pieces).any(|(a, b)| a.0.abs_diff(b.0) > 4 || a.1.abs_diff(b.1) > 4));
        if differs && let Some(r) = made(x, rate, &at, &s.pieces, s.worst, g.bpm, target) {
            ways.push((s.pieces, r));
        }
        if ways.len() > other {
            break;
        }
    }
    ways.into_iter().nth(other).map(|w| w.1)
}
/// The pieces of a way in samples, with the waves lined up at the seams, and the speed or the cut that makes it the length.
fn made(x: &[f32], rate: u32, at: &[i64], way: &[(usize, usize)], worst: f32, bpm: f64, target: i64) -> Option<Recut> {
    let mut pieces: Vec<Piece> = way.iter().map(|(a, b)| Piece { from: at[*a], to: at[*b] }).collect();
    // line the waves up: what comes in is shifted by a few milliseconds to where it fits best
    for k in 1..pieces.len() {
        let d = align(x, pieces[k - 1].to, pieces[k].from, rate);
        pieces[k].from += d;
    }
    let total: i64 = pieces.iter().map(|p| p.to - p.from).sum();
    let speed = total as f64 / target as f64;
    let (speed, cut) = if (speed - 1.0).abs() <= WIDEST_SPEED { (speed, 0) } else if total > target { (1.0, total - target) } else { return None };
    Some(Recut { pieces, len: total, speed, cut, roughness: (worst / 1.5).min(1.0), bpm })
}
/// Shift of `b` (at most 8 ms) that matches the signal around `a` best.
fn align(x: &[f32], a: i64, b: i64, rate: u32) -> i64 {
    let (reach, half) = ((0.008 * rate as f64) as i64, (0.02 * rate as f64) as i64);
    let get = |p: i64| usize::try_from(p).ok().and_then(|p| x.get(p)).copied().unwrap_or(0.0);
    let score = |d: i64| {
        let (mut xy, mut xx, mut yy) = (0.0f64, 1e-12f64, 1e-12f64);
        for i in (-half..half).step_by(2) {
            let (u, v) = (get(a + i) as f64, get(b + d + i) as f64);
            xy += u * v;
            xx += u * u;
            yy += v * v;
        }
        xy / (xx * yy).sqrt()
    };
    let base = score(0);
    let best = (-reach..=reach).map(|d| (d, score(d))).max_by(|p, q| p.1.total_cmp(&q.1)).unwrap_or((0, base));
    if best.1 > base + 0.02 { best.0 } else { 0 }
}
#[cfg(test)]
mod tests {
    use super::*;
    const SR: u32 = 48000;
    /// A song of 16 bars at 120: intro, verse, chorus, verse, chorus, outro; chords repeat, kicks and hats.
    fn song(secs: usize) -> Vec<f32> {
        let n = SR as usize * secs;
        let chords = [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7], [174.6, 220.0, 261.6], [164.8, 207.7, 246.9]];
        let mut r = crate::dsp::math::Rng(3);
        (0..n)
            .map(|i| {
                let t = i as f64 / SR as f64;
                let beat = t / 0.5;
                let bar = (beat / 4.0) as usize;
                let into = t % 0.5;
                let c = chords[bar % 4];
                let chorus = (bar / 8) % 2 == 1;
                let pad: f64 = c.iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() * if chorus { 0.07 } else { 0.04 };
                let kick = (2.0 * std::f64::consts::PI * (50.0 + 80.0 * (-into * 30.0).exp()) * into).sin() * (-into * 14.0).exp() * if beat as usize % 4 == 0 { 0.6 } else { 0.4 };
                let hat = if t % 0.25 < 0.02 { r.gauss() as f64 * 0.06 } else { 0.0 };
                (pad + kick + hat) as f32
            })
            .collect()
    }
    #[test]
    fn songs_become_shorter_and_longer_with_seams_on_beats() {
        let x = song(96);
        let g = beats(&x, SR).unwrap();
        assert!((g.bpm - 120.0).abs() < 0.5, "{}", g.bpm);
        for secs in [30.0, 47.3, 62.0, 130.0] {
            let target = (secs * SR as f64) as i64;
            let r = recut_on(&x, SR, &g, target, 0).unwrap_or_else(|| panic!("{secs}"));
            // the length is exact: the pieces at their speed, less the cut
            let len = ((r.len as f64 / r.speed) as i64 - r.cut - target).abs();
            assert!(len <= 1, "{secs}: {len} {r:?}");
            assert!((r.speed - 1.0).abs() <= LARGEST_SPEED && r.cut < SR as i64 * 4, "{r:?}");
            assert!(r.pieces[0].from == 0 && r.pieces.last().unwrap().to == x.len() as i64 && r.pieces.len() >= 2);
            for w in r.pieces.windows(2) {
                for p in [w[0].to, w[1].from] {
                    let off = g.beats.iter().map(|b| (b - p).abs()).min().unwrap();
                    assert!(off <= (0.0085 * SR as f64) as i64, "{secs}: {off}");
                }
                // bars stay whole
                let beat = |p: i64| (p as f64 / (0.5 * SR as f64)).round() as i64;
                assert_eq!((beat(w[0].to) - beat(w[1].from)).rem_euclid(4), 0, "{secs}");
            }
        }
        // every length that can be reached by the beats keeps the end: the last sound of the song is the last sound of what is left, at its place
        for half in 24..140 {
            let secs = half as f64 * 0.5;
            let target = (secs * SR as f64) as i64;
            let r = recut_on(&x, SR, &g, target, 0).unwrap_or_else(|| panic!("{secs}"));
            assert!(r.cut == 0 && (r.speed - 1.0).abs() <= WIDEST_SPEED && r.pieces.last().unwrap().to == x.len() as i64 && r.pieces[0].from == 0, "{secs}: {r:?}");
            assert!(((r.len as f64 / r.speed) as i64 - target).abs() <= 1, "{secs}: {r:?}");
        }
        // a length that whole bars nearly make is made by a little speed, with nothing heard at the seams; by half a bar only where the speed would be too much
        let r = recut_on(&x, SR, &g, 41 * SR as i64, 0).unwrap();
        assert!((0.015..0.04).contains(&(r.speed - 1.0).abs()) && r.roughness < 0.25 && r.cut == 0, "{r:?}");
        let r = recut_on(&x, SR, &g, 21 * SR as i64, 0).unwrap();
        assert!((r.speed - 1.0).abs() < 0.002 && r.cut == 0, "{r:?}");
        // another way is another way; what has no beat says so
        let (a, b) = (recut_on(&x, SR, &g, 40 * SR as i64, 0).unwrap(), recut_on(&x, SR, &g, 40 * SR as i64, 1).unwrap());
        assert_ne!(a.pieces, b.pieces);
        assert!(recut(&vec![0.0; SR as usize * 20], SR, SR as i64 * 10, 0).is_none());
    }
}
