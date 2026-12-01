//! When to cut: the rhythm of a film along its music.
use crate::music::Music;
use crate::seed::Seed;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pace {
    /// 1 = as the music asks; 2 = twice as many cuts.
    pub speed: f64,
    /// Seconds.
    pub shortest: f64,
    pub longest: f64,
}
impl Default for Pace {
    fn default() -> Self {
        Pace { speed: 1.0, shortest: 0.7, longest: 7.0 }
    }
}
/// The place of one shot.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Slot {
    /// Seconds from the start of the film.
    pub start: f64,
    pub end: f64,
    /// Index of its first beat within the music.
    pub beat: usize,
    pub beats: usize,
    pub energy: f32,
    pub section: String,
    /// The first shot of a section.
    pub opens: bool,
}
impl Slot {
    pub fn secs(&self) -> f64 {
        self.end - self.start
    }
}
/// Seconds a shot stands at a pace of 1.
fn wish(energy: f32) -> f64 {
    let e = energy.clamp(0.0, 1.0) as f64;
    5.2 - 3.9 * e.powf(0.85)
}
/// Places of the shots from beat `first` (the film begins there) up to `secs` of film; every edge is a beat, sections begin with a cut.
/// The film ends with a phrase, so it may be shorter or longer than `secs` by half a phrase.
pub fn slots(m: &Music, first: usize, secs: f64, p: &Pace, seed: u64) -> Vec<Slot> {
    let zero = m.at(first);
    let beat = 60.0 / m.bpm.max(20.0);
    let last = m.beats.len().max(first + 1);
    let mut r = Seed::new(seed);
    let mut out: Vec<Slot> = vec![];
    let mut b = first;
    while b < last {
        // beats to the next section
        let here = m.sections.iter().rposition(|s| s.beat <= b).unwrap_or(0);
        let s = &m.sections[here];
        let next = m.sections.get(here + 1).map_or(last, |n| n.beat.min(last));
        let whole = 16.min(next.saturating_sub(b));
        if whole == 0 {
            break;
        }
        let at = |n: usize| m.at(b + n) - zero;
        // the film ends where a whole, half or quarter of a phrase comes closest to the wanted length
        let whole = if at(whole) > secs {
            [0, whole / 4, whole / 2, whole].into_iter().filter(|n| *n > 0 || !out.is_empty()).min_by(|x, y| (at(*x) - secs).abs().total_cmp(&(at(*y) - secs).abs())).unwrap_or(whole)
        } else {
            whole
        };
        if whole == 0 || b > first && at(0) >= secs - 0.2 {
            break;
        }
        let base = base(wish(s.energy) / p.speed.max(0.05), beat, p);
        for n in phrase(whole, base, beat, p, &s.kind, &mut r) {
            let opens = b == s.beat || out.is_empty();
            out.push(Slot { start: m.at(b) - zero, end: m.at(b + n) - zero, beat: b, beats: n, energy: s.energy, section: s.kind.clone(), opens });
            b += n;
        }
    }
    // the end of the recording
    let stop = m.secs - zero;
    out.retain(|s| s.start < stop - 0.3);
    if let Some(l) = out.last_mut() {
        l.end = l.end.min(stop);
    }
    out
}
/// Beats of a typical shot.
fn base(secs: f64, beat: f64, p: &Pace) -> usize {
    let fits = |n: usize| n as f64 * beat >= p.shortest - 1e-9 && n as f64 * beat <= p.longest + 1e-9;
    let near = |n: &usize| (n.to_owned() as f64 * beat / secs).ln().abs();
    let best = [1usize, 2, 4, 8, 16].into_iter().filter(|n| fits(*n)).min_by(|a, b| near(a).total_cmp(&near(b)));
    // nothing of a power of two fits: the longest that does
    best.unwrap_or_else(|| ((p.longest / beat).floor() as usize).max(1))
}
/// Lengths of the shots of a phrase.
fn phrase(whole: usize, base: usize, beat: f64, p: &Pace, kind: &str, r: &mut Seed) -> Vec<usize> {
    let most = ((p.longest / beat + 1e-9).floor() as usize).max(1);
    let least = ((p.shortest / beat - 1e-9).ceil() as usize).max(1);
    let base = base.clamp(least.min(most), most);
    let mut v: Vec<usize> = vec![];
    let mut left = whole;
    while left > 0 {
        let n = base.min(left);
        v.push(n);
        left -= n;
    }
    // a stub joins its neighbour, or both share
    if v.len() > 1 && v[v.len() - 1] < least {
        let t = v.pop().unwrap_or(0);
        let l = v.len() - 1;
        v[l] += t;
        if v[l] > most {
            let half = v[l] / 2;
            v[l] -= half;
            v.push(half);
        }
    }
    let split = |v: &mut Vec<usize>, i: usize| {
        if v[i] >= 2 * least && v[i] >= 2 {
            let h = v[i] / 2;
            v[i] -= h;
            v.insert(i + 1, h);
        }
    };
    let join = |v: &mut Vec<usize>, i: usize| {
        if i + 1 < v.len() && v[i] + v[i + 1] <= most {
            let n = v.remove(i + 1);
            v[i] += n;
        }
    };
    if kind == "build" {
        // it gathers speed
        join(&mut v, 0);
        let l = v.len();
        if l >= 2 {
            split(&mut v, l - 1);
            let l = v.len();
            split(&mut v, l - 1);
        }
        return v;
    }
    let l = v.len();
    match r.below(5) {
        0 => {}
        1 if l >= 2 => split(&mut v, l - 1),
        2 if l >= 4 => join(&mut v, 0),
        3 if l >= 3 => {
            join(&mut v, 0);
            let l = v.len();
            split(&mut v, l - 1);
        }
        _ if l >= 4 => {
            split(&mut v, l / 2);
            join(&mut v, 0);
        }
        _ => {}
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::Section;
    fn music() -> Music {
        let mut m = Music::metronome(120.0, 64.0);
        let s = |start: f64, end: f64, energy, kind: &str| Section { start, end, beat: (start * 2.0) as usize, energy, kind: kind.into(), why: String::new() };
        m.sections = vec![s(0.0, 8.0, 0.1, "intro"), s(8.0, 24.0, 0.4, "verse"), s(24.0, 32.0, 0.6, "build"), s(32.0, 48.0, 1.0, "high"), s(48.0, 64.0, 0.1, "outro")];
        m
    }
    #[test]
    fn every_edge_is_a_beat_and_sections_open_with_a_cut() {
        for seed in 0..40 {
            for speed in [0.6, 1.0, 1.7] {
                let m = music();
                let p = Pace { speed, ..Default::default() };
                let v = slots(&m, 0, 64.0, &p, seed);
                assert_eq!(v, slots(&m, 0, 64.0, &p, seed), "the same seed");
                assert!(v.windows(2).all(|w| (w[0].end - w[1].start).abs() < 1e-9 && w[0].beat + w[0].beats == w[1].beat));
                assert!(v.iter().all(|s| m.off(s.start) < 1e-9 && s.secs() >= 0.69 && s.secs() <= 7.01), "{v:?}");
                for s in &m.sections {
                    assert!(v.iter().any(|x| (x.start - s.start).abs() < 1e-9 && x.opens), "{}: {v:?}", s.start);
                }
                let mean = |k: &str| {
                    let l: Vec<f64> = v.iter().filter(|s| s.section == k).map(|s| s.secs()).collect();
                    l.iter().sum::<f64>() / l.len() as f64
                };
                assert!(mean("high") < mean("verse") && mean("verse") <= 1.5 * mean("intro"), "{} {} {}", mean("high"), mean("verse"), mean("intro"));
            }
        }
        // seeds differ
        assert!((0..8).any(|s| slots(&music(), 0, 64.0, &Pace::default(), s) != slots(&music(), 0, 64.0, &Pace::default(), 99)));
    }
    #[test]
    fn a_film_ends_with_a_phrase() {
        let v = slots(&music(), 0, 30.0, &Pace::default(), 3);
        let end = v.last().unwrap().end;
        assert!((end - 30.0).abs() < 1e-9, "{end}");
        // odd tempo, nothing fits twice
        let m = Music::metronome(47.0, 60.0);
        let v = slots(&m, 0, 60.0, &Pace { longest: 3.0, shortest: 1.0, speed: 1.0 }, 1);
        assert!(!v.is_empty() && v.iter().all(|s| s.secs() <= 3.01), "{v:?}");
    }
}
