//! Leveler for speech: sentences come closer together, pauses and breaths are not raised with them.
mod common;
use common::*;
use pn_model::*;
use std::f64::consts::PI;

const RATE: usize = 48000;
/// Sentences of two to three seconds at very different levels, a breath before each, room in between: (samples, sentences, breaths, pauses).
fn talk() -> (Vec<f32>, Vec<(usize, usize)>, Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let levels = [-16.0, -30.0, -22.0, -34.0, -14.0, -27.0, -19.0, -33.0];
    let mut seed = 9u64;
    let mut noise = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 40) as f32 / (1u64 << 23) as f32) - 1.0
    };
    let (mut x, mut said, mut breaths, mut pauses) = (vec![], vec![], vec![], vec![]);
    for (i, l) in levels.iter().enumerate() {
        let a = x.len();
        x.extend((0..RATE).map(|_| noise() * 0.0006));
        pauses.push((a + RATE / 4, a + RATE * 5 / 8));
        // breath: 0.25 s of noise, about 18 LU below the softest sentence
        let b = x.len();
        x.extend((0..RATE / 4).map(|k| noise() * 0.0018 * (PI * k as f64 / (RATE / 4) as f64).sin() as f32));
        breaths.push((b, x.len()));
        let amp = 10f64.powf(l / 20.0);
        let n = RATE * (4 + i % 3) / 2;
        let s = x.len();
        x.extend((0..n).map(|k| {
            let t = k as f64 / RATE as f64;
            let syllable = 0.62 + 0.38 * (2.0 * PI * 4.2 * t).sin();
            let v: f64 = (1..12).map(|h| (2.0 * PI * 160.0 * h as f64 * t).sin() / (1.0 + 0.4 * h as f64)).sum();
            (v * amp * syllable) as f32 + noise() * 0.0006
        }));
        said.push((s, x.len()))
    }
    (x, said, breaths, pauses)
}
fn level(x: &[f32], r: (usize, usize)) -> f64 {
    let e: f64 = x[r.0..r.1].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (r.1 - r.0) as f64;
    10.0 * e.max(1e-15).log10()
}
fn run(x: &[f32], set: &[(&str, f32)]) -> Vec<f32> {
    let stereo: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
    let mut r = Rig::new(1);
    let n = x.len();
    let m = r.media(2, stereo);
    r.clip(0, m, 0.0, n as f64 / RATE as f64, 0.0);
    let mut e = Effect::new(500, "leveler");
    let s = schemas::audio_fx("leveler").unwrap();
    for (k, v) in set {
        e.params.set_f(s, k, *v).unwrap()
    }
    r.track_mut(0).afx.push(e);
    r.render(0, n).chunks_exact(2).map(|f| f[0]).collect()
}
fn spread(v: &[f64]) -> f64 {
    let m = v.iter().sum::<f64>() / v.len() as f64;
    v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64
}
#[test]
fn sentences_come_together_and_silence_stays_where_it_is() {
    let (x, said, breaths, pauses) = talk();
    let set = [("target", -20.0), ("max_gain", 20.0), ("max_cut", 20.0), ("speed", 100.0), ("floor", -62.0)];
    let mut speech = set.to_vec();
    speech.push(("speech", 1.0));
    let y = run(&x, &speech);
    // the variance of the loudness of what is said, from its first second on
    let of = |x: &[f32]| said.iter().map(|s| level(x, (s.0 + RATE * 3 / 4, s.1))).collect::<Vec<_>>();
    let (a, b) = (spread(&of(&x)), spread(&of(&y)));
    assert!(b <= 0.4 * a, "variance {a:.1} -> {b:.1}: {:?}", of(&y));
    // pauses and breaths
    for (i, p) in pauses.iter().enumerate() {
        let d = level(&y, *p) - level(&x, *p);
        assert!(d <= 0.5, "pause {i} is raised by {d:.1} dB");
    }
    for (i, p) in breaths.iter().enumerate().skip(1) {
        let d = level(&y, *p) - level(&x, *p);
        assert!(d <= 3.0, "breath {i} is raised by {d:.1} dB");
    }
    // without it they are: that is what the switch is for
    let z = run(&x, &set);
    assert!(pauses.iter().any(|p| level(&z, *p) - level(&x, *p) > 6.0));
    // the same by the meter of broadcast: the short-term loudness (3 s) of every second of it
    let st = |x: &[f32]| -> Vec<f64> {
        let s: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
        let mut m = pn_audio::loudness::Loudness::stereo(RATE as f64);
        let all: Vec<f64> = s.chunks(2 * RATE).map(|c| { m.push_interleaved(c); m.live().short_term as f64 }).collect();
        all[3..].iter().copied().filter(|v| *v > -60.0).collect()
    };
    let (a, b) = (spread(&st(&x)), spread(&st(&y)));
    assert!(b <= 0.4 * a, "short-term variance {a:.1} -> {b:.1}");
    // output gain
    let mut louder = speech.clone();
    louder.push(("output", 6.0));
    let o = run(&x, &louder);
    assert!((level(&o, said[2]) - level(&y, said[2]) - 6.0).abs() < 0.1);
}
/// The range: what lies within it stays as it is, what lies outside of it comes to its edge, and not into it.
#[test]
fn what_is_in_the_range_is_left_alone() {
    let (x, said, _, _) = talk();
    let set = [("target", -20.0), ("max_gain", 20.0), ("max_cut", 20.0), ("speed", 100.0), ("floor", -62.0), ("speech", 1.0)];
    let of = |x: &[f32]| said.iter().map(|s| level(x, (s.0 + RATE * 3 / 4, s.1))).collect::<Vec<_>>();
    let before = of(&x);
    // what the target is on this scale
    let whole = of(&run(&x, &set));
    let target = whole.iter().sum::<f64>() / whole.len() as f64;
    for range in [6.0f32, 12.0] {
        let mut s = set.to_vec();
        s.push(("range", range));
        let after = of(&run(&x, &s));
        let half = range as f64 / 2.0;
        for (i, (a, b)) in before.iter().zip(&after).enumerate() {
            let want = a.clamp(target - half, target + half);
            assert!((b - want).abs() <= 1.5, "range {range}, sentence {i}: {a:.1} -> {b:.1}, not {want:.1}");
        }
        assert!(spread(&after) > 1.5 * spread(&whole), "{:.1} {:.1}", spread(&after), spread(&whole));
    }
    // one that is as wide as everything that is said: nothing moves
    let mut s = set.to_vec();
    s.extend([("range", 24.0), ("target", -24.0)]);
    let after = of(&run(&x, &s));
    assert!(before.iter().zip(&after).all(|(a, b)| (a - b).abs() <= 0.6), "{before:.1?} {after:.1?}");
}
/// The most it raises and lowers, and the floor below which nothing is listened to.
#[test]
fn it_goes_no_further_than_it_may() {
    let (x, said, _, _) = talk();
    let of = |x: &[f32]| said.iter().map(|s| level(x, (s.0 + RATE * 3 / 4, s.1))).collect::<Vec<_>>();
    let before = of(&x);
    let after = of(&run(&x, &[("target", -20.0), ("max_gain", 4.0), ("max_cut", 2.0), ("speed", 100.0), ("floor", -62.0)]));
    let moved: Vec<f64> = after.iter().zip(&before).map(|(a, b)| a - b).collect();
    assert!(moved.iter().all(|m| (-2.1..=4.1).contains(m)), "{moved:.1?}");
    assert!(moved.iter().any(|m| *m > 3.5) && moved.iter().any(|m| *m < -1.5), "{moved:.1?}");
    // everything is below the floor: the sound is the one that came, later by the look-ahead that is taken out again
    let y = run(&x, &[("target", -20.0), ("max_gain", 20.0), ("max_cut", 20.0), ("speed", 100.0), ("floor", -20.0)]);
    let quiet: Vec<usize> = (0..said.len()).filter(|i| before[*i] < -28.0).collect();
    let first = quiet[0];
    assert!(said[..first].iter().zip(&before).all(|(_, b)| *b > -22.0), "the first one is heard");
    // a quiet sentence below the floor keeps the gain of the one before: it is never raised for its own sake
    let z = run(&x, &[("target", -20.0), ("max_gain", 20.0), ("max_cut", 20.0), ("speed", 100.0), ("floor", -62.0)]);
    for i in quiet {
        let (a, b) = (level(&y, said[i]) - level(&x, said[i]), level(&z, said[i]) - level(&x, said[i]));
        assert!(a < 3.0 && b > 6.0, "sentence {i}: {a:.1} below the floor, {b:.1} above it");
    }
}
/// Breaths go down by what is asked for, and nothing else does: not the words, not their first moment, not the consonants that are air, not soft speech,
/// not the room.
#[test]
fn breaths_are_turned_down() {
    let (mut x, said, breaths, pauses) = talk();
    // an "f" of 140 ms in the middle of every sentence, 22 dB below it, and a long "sh" near its end, 3 dB below it
    let mut seed = 5u64;
    let mut hiss = vec![];
    for s in &said {
        for (a, n, below) in [((s.0 + s.1) / 2, RATE * 14 / 100, 22.0), (s.1 - RATE * 6 / 10, RATE * 3 / 10, 3.0)] {
            let amp = 10f64.powf((level(&x, *s) - below) / 20.0) as f32;
            let mut last = 0.0f32;
            for v in &mut x[a..a + n] {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let w = ((seed >> 40) as f32 / (1u64 << 23) as f32) - 1.0;
                // (high: the difference of noise)
                *v = (w - last) * amp * 1.2;
                last = w;
            }
            hiss.push((a, a + n));
        }
    }
    let set = [("target", -20.0), ("max_gain", 12.0), ("max_cut", 12.0), ("speed", 60.0), ("floor", -62.0), ("speech", 1.0)];
    let with = |db: f32| { let mut s = set.to_vec(); s.push(("breaths", db)); run(&x, &s) };
    let (y, z) = (with(0.0), with(12.0));
    for (i, b) in breaths.iter().enumerate().skip(1) {
        let d = level(&z, *b) - level(&y, *b);
        // (its first and last moments are on the way there and back)
        let core = (b.0 + RATE * 6 / 100, b.0 + RATE * 17 / 100);
        let c = level(&z, core) - level(&y, core);
        assert!(d <= -7.0 && (-12.3..=-10.5).contains(&c), "breath {i}: {d:.1} dB, its middle {c:.1}");
    }
    for (i, s) in said.iter().enumerate() {
        let same = |r: (usize, usize)| (level(&z, r) - level(&y, r)).abs();
        assert!(same(*s) <= 0.1 && same((s.0, s.0 + RATE / 10)) <= 0.3 && same((s.1 - RATE / 10, s.1)) <= 0.1, "sentence {i}: {:.2} {:.2} {:.2}", same(*s), same((s.0, s.0 + RATE / 10)), same((s.1 - RATE / 10, s.1)));
        for h in [hiss[2 * i], hiss[2 * i + 1]] {
            assert!(same(h) <= 0.3, "the consonant of sentence {i}: {:.1}", same(h));
        }
    }
    // the room is no breath: what is below the floor is not turned down either
    for (i, p) in pauses.iter().enumerate() {
        assert!((level(&z, *p) - level(&y, *p)).abs() <= 0.1, "pause {i}: {:.1}", level(&z, *p) - level(&y, *p));
    }
    // half of it is half of it
    let h = with(6.0);
    let core = (breaths[3].0 + RATE * 6 / 100, breaths[3].0 + RATE * 17 / 100);
    assert!((level(&h, core) - level(&y, core) + 6.0).abs() <= 0.5);
}
