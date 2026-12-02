//! Who speaks, by the levels of several microphones, and which angle to show for it: shots of a least length, reactions in long ones, a wide
//! shot when several speak. The same sound and rules always give the same cuts.
use super::sync::MonoSource;
use crate::dsp::biquad::{Biquad, rbj};
use crate::dsp::math::log2_fast;
use rayon::prelude::*;

/// Seconds between two decisions.
pub const STEP: f64 = 0.1;
/// Below this nothing was recorded.
const NOTHING: f32 = -200.0;

/// Level of the voice band (420 to 3800 Hz) in dB for every step of [0, steps); `local` gives the second of the recording at a step.
pub fn levels(s: &dyn MonoSource, rate: u32, steps: usize, local: &(dyn Fn(f64) -> f64 + Sync)) -> Vec<f32> {
    const CHUNK: usize = 600;
    let n = (rate as f64 * STEP).round() as usize;
    let warm = rate as usize / 20;
    (0..steps.div_ceil(CHUNK))
        .into_par_iter()
        .flat_map_iter(|c| {
            let (a, b) = (c * CHUNK, ((c + 1) * CHUNK).min(steps));
            let mut buf = vec![0.0f32; n + warm];
            (a..b)
                .map(|k| {
                    let at = local(k as f64 * STEP) * rate as f64;
                    if at + n as f64 <= 0.0 || at >= s.frames() as f64 {
                        return NOTHING;
                    }
                    s.read(at.round() as i64 - warm as i64, &mut buf);
                    // wind and rumble lie below the voice: two steep steps keep them out
                    let hp = || Biquad::new(rbj::highpass(rate as f64, 420.0, 0.7));
                    let mut band = [hp(), hp(), Biquad::new(rbj::lowpass(rate as f64, 3800.0_f64.min(rate as f64 * 0.45), 0.7))];
                    let mut e = 0.0f64;
                    for (i, v) in buf.iter().enumerate() {
                        let y = band.iter_mut().fold(*v as f64, |y, b| b.tick1(y));
                        if i >= warm {
                            e += y * y;
                        }
                    }
                    3.0103 * log2_fast((e / n as f64) as f32 + 1e-12)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}
/// Who speaks at a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    Nobody,
    One(usize),
    Several,
}
fn percentile(v: &mut [f32], p: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}
/// The steps in which somebody speaks, whoever it is: sound above the noise of its microphone, on more than one of them when there are several. What one
/// alone hears is its own noise, unless it stands far out.
pub fn speech(l: &[Vec<f32>]) -> Vec<bool> {
    let n = l.iter().map(Vec::len).min().unwrap_or(0);
    let m = l.len();
    let here = |i: usize, k: usize| l[i][k] > NOTHING;
    let floor: Vec<f32> = l.iter().map(|v| percentile(&mut v[..n].iter().copied().filter(|x| *x > NOTHING).collect::<Vec<_>>(), 0.1)).collect();
    (0..n)
        .map(|k| {
            let mut above: Vec<f32> = (0..m).filter(|i| here(*i, k)).map(|i| l[i][k] - floor[i]).collect();
            above.sort_by(|a, b| b.total_cmp(a));
            above.first().is_some_and(|a| *a > 9.0) && above.get(1).is_none_or(|b| *b > 2.0 || above[0] > 14.0)
        })
        .collect()
}
/// A mouth whose opening goes this much to and fro (in distances between the eyes) speaks; one below the second does not.
pub const MOVES: f32 = 0.030;
pub const RESTS: f32 = 0.014;
/// What mouths add to what was heard. `lips[angle][step]`: how much the mouth of the one face there moves, None: it cannot be told, and the sound alone
/// says. Where the microphones say nothing about who (they hear the same, or several voices), the one mouth that moves does; a mouth that is seen to rest
/// while another one moves is not the one that speaks, whatever its microphone hears.
pub fn with_lips(voices: &[Voice], speech: &[bool], lips: &[Vec<Option<f32>>]) -> Vec<Voice> {
    let n = voices.len().min(speech.len());
    let at = |a: usize, k: usize| lips[a].get(k).copied().flatten();
    let raw: Vec<Voice> = (0..n)
        .map(|k| {
            if !speech[k] && voices[k] == Voice::Nobody {
                return Voice::Nobody;
            }
            let mut known: Vec<(f32, usize)> = (0..lips.len()).filter_map(|a| Some((at(a, k)?, a))).collect();
            known.sort_by(|x, y| y.0.total_cmp(&x.0));
            let clear = match known[..] {
                [(m, a), (o, _), ..] if m > MOVES && (o < RESTS || o * 2.0 < m) => Some(a),
                [(m, a)] if m > MOVES => Some(a),
                _ => None,
            };
            let moving = known.iter().filter(|x| x.0 > MOVES).count();
            match (voices[k], clear) {
                (Voice::One(i), Some(a)) if i != a && at(i, k).is_some_and(|m| m < RESTS) => Voice::One(a),
                // (one face alone cannot say that the others rest)
                (Voice::Several, Some(a)) if known.len() > 1 => Voice::One(a),
                (Voice::Nobody, Some(a)) => Voice::One(a),
                (Voice::Nobody, None) if moving > 1 => Voice::Several,
                (v, _) => v,
            }
        })
        .collect();
    settled(&raw)
}
/// What most of half a second says.
fn settled(raw: &[Voice]) -> Vec<Voice> {
    let n = raw.len();
    (0..n)
        .map(|k| {
            let w = &raw[k.saturating_sub(2)..(k + 3).min(n)];
            *w.iter().max_by_key(|v| (w.iter().filter(|x| x == v).count(), **v == raw[k], matches!(v, Voice::One(_)))).unwrap_or(&Voice::Nobody)
        })
        .collect()
}
/// Every microphone hears everybody. How much louder one is than another depends on who speaks: a microphone that is louder than each of the
/// others (than it usually is against them) has its speaker speaking. Gains, noise, microphones that come and go and those without a speaker of
/// their own do not matter.
pub fn speakers(l: &[Vec<f32>]) -> Vec<Voice> {
    let n = l.iter().map(Vec::len).min().unwrap_or(0);
    let m = l.len();
    let here = |i: usize, k: usize| l[i][k] > NOTHING;
    let speech = speech(l);
    // for each pair the middle between its two ways, and how far these are apart; None: it has only one
    let pair = |i: usize, j: usize| -> Option<(f32, f32)> {
        let mut v: Vec<f32> = (0..n).filter(|k| speech[*k] && here(i, *k) && here(j, *k)).map(|k| l[i][k] - l[j][k]).collect();
        if v.len() < 10 {
            return None;
        }
        let (lo, hi) = (percentile(&mut v, 0.08), percentile(&mut v, 0.94));
        (hi - lo >= 4.0).then_some((0.5 * (lo + hi), hi - lo))
    };
    let pairs: Vec<Vec<Option<(f32, f32)>>> = (0..m).map(|i| (0..m).map(|j| if i == j { None } else { pair(i, j) }).collect()).collect();
    let raw: Vec<Voice> = (0..n)
        .map(|k| {
            if !speech[k] {
                return Voice::Nobody;
            }
            let score = |i: usize| -> Option<f32> {
                let against = (0..m).filter(|j| here(*j, k)).filter_map(|j| pairs[i][j].map(|(c, w)| (l[i][k] - l[j][k] - c) / w));
                if here(i, k) { against.min_by(f32::total_cmp) } else { None }
            };
            let best = (0..m).filter_map(|i| score(i).map(|s| (s, i))).max_by(|a, b| a.0.total_cmp(&b.0));
            match best {
                Some((s, i)) if s > 0.04 => Voice::One(i),
                Some(_) => Voice::Several,
                // microphones that all hear the same say nothing about who
                None => Voice::Nobody,
            }
        })
        .collect();
    settled(&raw)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// Seconds no shot is shorter than (reactions have a length of their own).
    pub min_shot: f64,
    /// A shot longer than this gets a reaction; 0 = never.
    pub max_shot: f64,
    /// Length of a reaction; 0 = none.
    pub reaction: f64,
    /// Cuts come this much before the voice.
    pub lead: f64,
    /// Seconds of wide shot at the start.
    pub opening: f64,
    /// Angles that show everybody: for several voices, silence and the opening.
    pub wide: Vec<usize>,
    /// The mouths in the pictures are looked at too.
    pub lips: bool,
}
impl Default for Rules {
    fn default() -> Self {
        Rules { min_shot: 2.0, max_shot: 12.0, reaction: 2.5, lead: 0.2, opening: 0.0, wide: vec![], lips: true }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Opening,
    Speaks,
    Several,
    Silence,
    Reaction,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Shot {
    /// Seconds from the start.
    pub at: f64,
    pub angle: usize,
    pub why: Why,
}
/// The angle of every step: shots of at least `min` steps that show the voices with the fewest wrong steps and cuts. `shows` = the angle has a
/// picture there.
fn path(voices: &[Voice], angles: usize, min: usize, wide: &[usize], shows: &dyn Fn(usize, usize) -> bool) -> Vec<usize> {
    // what it costs to show an angle, and to cut
    let cost = |v: Voice, a: usize, k: usize| -> f32 {
        let broad = wide.contains(&a);
        let c = match v {
            Voice::One(s) if s == a => 0.0,
            Voice::One(_) if broad => 0.45,
            Voice::One(_) => 1.0,
            Voice::Several if broad => 0.0,
            Voice::Several => 0.35,
            Voice::Nobody if broad => 0.1,
            Voice::Nobody => 0.12,
        };
        if shows(a, k) { c } else { c + 50.0 }
    };
    const CUT: f32 = 3.0;
    let (n, min) = (voices.len(), min.max(1));
    if n == 0 || angles == 0 {
        return vec![];
    }
    // state: angle and how long it has been shown, up to `min`
    let s = |a: usize, d: usize| a * min + d;
    let mut now = vec![f32::MAX; angles * min];
    let mut from: Vec<u32> = Vec::with_capacity(n * angles * min);
    for k in 0..n {
        let mut next = vec![f32::MAX; angles * min];
        let mut back = vec![u32::MAX; angles * min];
        // the cheapest angle that may be left
        let mut ready: Vec<(f32, usize)> = (0..angles).map(|a| (now[s(a, min - 1)], a)).collect();
        ready.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        for a in 0..angles {
            let c = cost(voices[k], a, k);
            if k == 0 {
                next[s(a, 0)] = c;
                continue;
            }
            for d in 0..min {
                // goes on
                let to = (d + 1).min(min - 1);
                let v = now[s(a, d)] + c;
                if now[s(a, d)] < f32::MAX && v < next[s(a, to)] {
                    (next[s(a, to)], back[s(a, to)]) = (v, s(a, d) as u32);
                }
            }
            // begins
            if let Some((v, b)) = ready.iter().find(|x| x.1 != a && x.0 < f32::MAX) {
                let v = v + c + CUT;
                if v < next[s(a, 0)] {
                    (next[s(a, 0)], back[s(a, 0)]) = (v, s(*b, min - 1) as u32);
                }
            }
        }
        now = next;
        from.extend(back);
    }
    // the last shot may be short only when there is nothing else
    let end = (0..angles).map(|a| s(a, min - 1)).min_by(|x, y| now[*x].total_cmp(&now[*y])).filter(|x| now[*x] < f32::MAX);
    let mut at = end.or_else(|| (0..angles * min).min_by(|x, y| now[*x].total_cmp(&now[*y]))).unwrap_or(0);
    let mut out = vec![0; n];
    for k in (0..n).rev() {
        out[k] = at / min;
        at = from[k * angles * min + at] as usize;
        if k > 0 && at == u32::MAX as usize {
            break;
        }
    }
    out
}
/// Shots for what was heard. `angles` counts the pictures to choose from; voices beyond them are shown wide.
pub fn cut(voices: &[Voice], angles: usize, r: &Rules, shows: &dyn Fn(usize, usize) -> bool) -> Vec<Shot> {
    let n = voices.len();
    let steps = |s: f64| (s / STEP).round().max(0.0) as usize;
    let min = steps(r.min_shot).max(1);
    let wide: Vec<usize> = r.wide.iter().copied().filter(|a| *a < angles).collect();
    let mut v = voices.to_vec();
    // whose picture is not there cannot be shown
    for x in &mut v {
        if matches!(x, Voice::One(a) if *a >= angles) {
            *x = Voice::Several;
        }
    }
    let mut shown = path(&v, angles, min, &wide, shows);
    let open = steps(r.opening).min(n);
    if let (Some(w), true) = (wide.first(), open > 0) {
        shown[..open].fill(*w);
        // what follows is not shorter than a shot
        let next = shown[open.min(n - 1)..].iter().take_while(|a| **a == shown[open.min(n - 1)]).count();
        if open < n && next < min {
            let a = shown[(open + next).min(n - 1)];
            shown[open..(open + next).min(n)].fill(a);
        }
    }
    let mut out: Vec<(usize, usize, Why)> = vec![];
    let mut k = 0;
    while k < n {
        let len = shown[k..].iter().take_while(|a| **a == shown[k]).count();
        let heard = &v[k..k + len];
        let count = |f: &dyn Fn(&Voice) -> bool| heard.iter().filter(|x| f(x)).count();
        let own = count(&|x| *x == Voice::One(shown[k]));
        let several = count(&|x| *x == Voice::Several);
        let why = if k < open && wide.contains(&shown[k]) {
            Why::Opening
        } else if own >= several && own > 0 {
            Why::Speaks
        } else if several > 0 || count(&|x| matches!(x, Voice::One(_))) > 0 {
            Why::Several
        } else {
            Why::Silence
        };
        out.push((k, shown[k], why));
        // a reaction in the middle of a long one, where the voice rests; again and again
        let (most, react) = (steps(r.max_shot), steps(r.reaction));
        if most > 0 && react > 0 && why == Why::Speaks {
            let (mut a, end) = (k, k + len);
            let mut turn = 0;
            while end - a > most && end - a >= 2 * min + react {
                let want = a + (most * 3 / 4).max(min);
                let (lo, hi) = ((want.saturating_sub(min)).max(a + min), (want + min).min(end - min - react));
                if lo > hi {
                    break;
                }
                let rest = (lo..=hi).min_by_key(|i| (v[*i] == Voice::One(shown[k]), i.abs_diff(want))).unwrap_or(want);
                // who spoke last, who speaks next, then anybody; never the same twice while there are others
                let spoken = |i: usize| if let Voice::One(s) = v[i] { (s != shown[k]).then_some(s) } else { None };
                let mut options: Vec<usize> = [(0..rest).rev().find_map(spoken), (rest..n).find_map(spoken)].into_iter().flatten().collect();
                options.extend((0..angles).filter(|x| *x != shown[k]));
                let mut seen = std::collections::HashSet::new();
                options.retain(|x| seen.insert(*x) && (rest..rest + react).all(|i| shows(*x, i)));
                let Some(angle) = options.get(turn % options.len().max(1)).copied() else { break };
                out.push((rest, angle, Why::Reaction));
                out.push((rest + react, shown[k], Why::Speaks));
                turn += 1;
                a = rest + react;
            }
        }
        k += len;
    }
    let lead = steps(r.lead);
    let mut shots: Vec<Shot> = vec![];
    for (i, (k, angle, why)) in out.iter().enumerate() {
        // before the voice, as far as the shot before stays long enough
        let fixed = *why == Why::Reaction || i > 0 && matches!(out[i - 1].2, Why::Reaction | Why::Opening);
        let before = if i == 0 || fixed { 0 } else { lead.min(k.saturating_sub(out[i - 1].0).saturating_sub(min)) };
        shots.push(Shot { at: (k - before) as f64 * STEP, angle: *angle, why: *why });
    }
    shots.dedup_by(|b, a| b.angle == a.angle);
    shots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::math::Rng;
    /// Voices of one to four seconds with pauses: speech by microphone, labels per step.
    fn dialogue(people: usize, secs: usize, seed: u64, bleed_db: f32, gains: &[f32], noise: f32) -> (Vec<Vec<f32>>, Vec<Voice>) {
        let mut r = Rng(seed);
        let rate = 16000;
        let mut dry = vec![vec![0.0f32; secs * rate]; people];
        let mut label = vec![Voice::Nobody; secs * 10];
        let mut at = 0;
        let mut who = 0;
        while at < secs * rate {
            let len = (rate as f64 * (1.5 + 4.0 * r.unit())) as usize;
            let mut k = at;
            while k < (at + len).min(secs * rate) {
                // syllables
                let syl = (rate as f64 * (0.12 + 0.15 * r.unit())) as usize;
                let f = 140.0 + 60.0 * who as f64 + 60.0 * r.unit();
                let mut b = Biquad::new(rbj::bandpass(rate as f64, 500.0 + 1500.0 * r.unit(), 2.0));
                for i in 0..syl.min(secs * rate - k) {
                    let w = (std::f64::consts::PI * i as f64 / syl as f64).sin();
                    let x = (0..12).map(|h| (std::f64::consts::TAU * f * (h + 1) as f64 * i as f64 / rate as f64).sin()).sum::<f64>() * 0.08 + r.gauss() as f64 * 0.05;
                    dry[who][k + i] = (b.tick1(x) * w) as f32;
                }
                k += syl + (rate as f64 * 0.03) as usize;
            }
            for s in at * 10 / rate..((at + len) * 10 / rate).min(label.len()) {
                label[s] = Voice::One(who);
            }
            at += len + (rate as f64 * (0.1 + 0.4 * r.unit())) as usize;
            who = (who + 1 + (r.unit() * (people - 1) as f64) as usize) % people;
        }
        let b = 10f32.powf(bleed_db / 20.0);
        let mics = (0..people)
            .map(|m| (0..secs * rate).map(|i| gains[m] * (dry.iter().enumerate().map(|(p, d)| d[i] * if p == m { 1.0 } else { b }).sum::<f32>() + r.gauss() * noise)).collect())
            .collect();
        (mics, label)
    }
    fn heard(mics: &[Vec<f32>], secs: usize) -> Vec<Voice> {
        speakers(&mics.iter().map(|m| levels(m, 16000, secs * 10, &|t| t)).collect::<Vec<_>>())
    }
    fn accuracy(got: &[Voice], want: &[Voice]) -> f64 {
        let spoken: Vec<usize> = (0..want.len()).filter(|k| want[*k] != Voice::Nobody).collect();
        spoken.iter().filter(|k| got[**k] == want[**k]).count() as f64 / spoken.len() as f64
    }
    #[test]
    fn speakers_are_told_apart_by_level() {
        for (people, bleed, gains, seed) in [(2, -8.0, vec![1.0, 0.15], 1u64), (3, -6.0, vec![1.0, 3.0, 0.4], 2), (4, -10.0, vec![1.0; 4], 3)] {
            let (mics, label) = dialogue(people, 120, seed, bleed, &gains, 0.0015);
            let a = accuracy(&heard(&mics, 120), &label);
            println!("auto switch: {people} speakers, bleed {bleed} dB: {:.1} % of the spoken steps", a * 100.0);
            assert!(a >= 0.9, "{people}: {a}");
        }
    }
    #[test]
    fn a_microphone_without_a_speaker_is_never_chosen() {
        let (mut mics, label) = dialogue(2, 120, 9, -8.0, &[1.0, 1.0], 0.0015);
        // a camera across the room hears both
        let far: Vec<f32> = mics[0].iter().zip(&mics[1]).map(|(a, b)| 0.2 * (a + b)).collect();
        mics.push(far);
        let got = heard(&mics, 120);
        assert!(!got.contains(&Voice::One(2)));
        assert!(accuracy(&got, &label) >= 0.9);
    }
    #[test]
    fn shots_keep_their_least_length_and_long_ones_get_reactions() {
        // 0 speaks for 40 s, 1 interjects for half a second, then 1 for 10 s, then both
        let mut v = vec![Voice::One(0); 400];
        v[100..105].fill(Voice::One(1));
        v[200..203].fill(Voice::Nobody);
        v.extend(vec![Voice::One(1); 100]);
        v.extend(vec![Voice::Several; 60]);
        let r = Rules { wide: vec![2], ..Default::default() };
        let s = cut(&v, 3, &r, &|_, _| true);
        let len = |i: usize| s.get(i + 1).map_or(56.0, |x| x.at) - s[i].at;
        for i in 0..s.len() {
            assert!(len(i) >= if s[i].why == Why::Reaction { 2.5 } else { 2.0 } - 1e-9, "{i}: {} {s:?}", len(i));
            assert!(len(i) <= 12.0 + 2.1 || s[i].angle != 0, "{s:?}");
        }
        assert!(s.iter().any(|x| x.why == Why::Reaction && x.angle == 1));
        assert!(!s.iter().any(|x| (x.at - 10.0).abs() < 1.0 && x.why == Why::Speaks && x.angle == 1), "a word is no reason to cut: {s:?}");
        let one = s.iter().find(|x| x.angle == 1 && x.why == Why::Speaks).unwrap();
        assert!((one.at - 39.8).abs() < 0.15, "before the voice: {one:?}");
        assert_eq!((s.last().unwrap().angle, s.last().unwrap().why), (2, Why::Several));
        assert_eq!(s, cut(&v, 3, &r, &|_, _| true), "the same again");
        // an angle that is not there is not shown
        let s = cut(&v, 3, &r, &|a, k| a != 1 || k < 100);
        assert!(s.iter().all(|x| x.angle != 1 || x.at < 10.0), "{s:?}");
        let s = cut(&v, 3, &Rules { opening: 3.0, ..r }, &|_, _| true);
        assert_eq!((s[0].angle, s[0].why, s[1].at), (2, Why::Opening, 3.0));
    }
}
