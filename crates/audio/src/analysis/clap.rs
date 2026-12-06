//! The clap of a slate in a recording: wood on wood. It begins within a few thousandths of a second out of something quieter, has all frequencies, and is gone after a
//! tenth of a second, where a syllable or music goes on. What is found is as exact as a sample.
use super::sync::MonoSource;

#[derive(Copy, Clone, Debug, PartialEq, serde::Serialize)]
pub struct Clap {
    /// The sample at which it begins.
    pub at: i64,
    /// 0 to 1.
    pub sure: f32,
}
/// Hops a second, and how far from each other two claps are at least (seconds).
const HOPS: i64 = 500;
const APART: i64 = HOPS / 2;
/// How sure something is worth telling.
pub const LEAST: f32 = 0.25;

/// 0 at `a`, 1 at `b` and beyond.
fn ramp(x: f64, a: f64, b: f64) -> f64 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}
fn db(a: f64, b: f64) -> f64 {
    10.0 * ((a + 1e-14) / (b + 1e-14)).log10()
}
/// The claps between two samples, the surest first.
pub fn claps(src: &dyn MonoSource, rate: u32, from: i64, to: i64) -> Vec<Clap> {
    let hop = (rate as i64 / HOPS).max(1);
    let (from, to) = (from.max(0), to.min(src.frames()));
    let n = (to - from) / hop;
    if n < 8 {
        return vec![];
    }
    // the power of every hop, high frequencies (each sample against most of the one before) and all of them
    let (mut high, mut all) = (Vec::with_capacity(n as usize), Vec::with_capacity(n as usize));
    let mut buf = vec![0f32; (hop * 4096) as usize];
    let mut before = 0f32;
    for block in (0..n).step_by(4096) {
        let k = (n - block).min(4096);
        let b = &mut buf[..(k * hop) as usize];
        src.read(from + block * hop, b);
        for h in b.chunks(hop as usize) {
            let (mut e, mut a) = (0f64, 0f64);
            for x in h {
                let y = (x - 0.95 * before) as f64;
                e += y * y;
                a += (*x as f64).powi(2);
                before = *x;
            }
            high.push(e / hop as f64);
            all.push(a / hop as f64);
        }
    }
    let n = n as usize;
    let mut sum = vec![0f64; n + 1];
    let mut whole = vec![0f64; n + 1];
    for i in 0..n {
        sum[i + 1] = sum[i] + high[i];
        whole[i + 1] = whole[i] + all[i];
    }
    let mean = |s: &[f64], a: i64, b: i64| {
        let (a, b) = (a.clamp(0, n as i64) as usize, b.clamp(0, n as i64) as usize);
        if b > a { (s[b] - s[a]) / (b - a) as f64 } else { 0.0 }
    };
    // how loud the loudest of the recording are: a clap is among them
    let mut tops: Vec<f64> = high.chunks(HOPS as usize / 10).map(|c| c.iter().copied().fold(0.0, f64::max)).collect();
    tops.sort_by(f64::total_cmp);
    let loud = tops[(tops.len() - 1) * 98 / 100];
    let mut v: Vec<(f64, usize)> = vec![];
    for i in 0..n {
        let e = high[i];
        let (a, b) = (i.saturating_sub(12), (i + 13).min(n));
        if e < 1e-9 || high[a..b].iter().any(|x| *x > e) {
            continue;
        }
        let k = i as i64;
        // out of something quieter (200 to 10 ms before), within three hops
        let rise = ramp(db(e, mean(&sum, k - 100, k - 5)), 12.0, 26.0);
        let sudden = ramp(db(e, mean(&sum, k - 6, k - 3)), 8.0, 18.0);
        // gone after 80 to 180 ms: in all frequencies, where a vowel goes on
        let gone = ramp(db(e, mean(&sum, k + 40, k + 90)), 12.0, 24.0) * ramp(db(mean(&whole, k - 1, k + 8), mean(&whole, k + 40, k + 90)), 6.0, 16.0);
        // a thump has no high frequencies
        let bright = ramp(db(e, mean(&whole, k - 1, k + 3)), -12.0, -3.0);
        let strong = ramp(db(e, loud), -16.0, -3.0);
        let s = rise * sudden * gone * bright * strong;
        if s >= LEAST as f64 {
            v.push((s, i))
        }
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<(Clap, usize)> = vec![];
    for (s, i) in v {
        if out.iter().any(|o| o.1.abs_diff(i) < APART as usize) {
            continue;
        }
        // the first sample that stands out of what was there before, from three hops before the loudest one on
        let a = from + (i as i64 - 3).max(0) * hop;
        let mut b = vec![0f32; (hop * 4) as usize];
        src.read(a, &mut b);
        let top = b.iter().fold(0f32, |m, x| m.max(x.abs()));
        let at = b.iter().position(|x| x.abs() >= 0.25 * top).unwrap_or(0) as i64 + a;
        out.push((Clap { at, sure: s as f32 }, i));
    }
    out.into_iter().map(|o| o.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const SR: u32 = 48_000;
    struct Rng(u64);
    impl Rng {
        fn f(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f64 / (1u64 << 31) as f64 * 2.0 - 1.0) as f32
        }
    }
    /// Somebody speaks (syllables of a voice with hiss between them), in a room that hums.
    fn speech(secs: f64, seed: u64) -> Vec<f32> {
        let mut r = Rng(seed);
        let n = (secs * SR as f64) as usize;
        let (mut v, mut t) = (vec![0f32; n], 0.2);
        while t < secs - 0.6 {
            let (len, f, g) = (0.12 + 0.1 * r.f().abs() as f64, 110.0 + 60.0 * r.f() as f64, 0.1 + 0.15 * r.f().abs());
            let (a, m) = ((t * SR as f64) as usize, (len * SR as f64) as usize);
            for i in 0..m {
                let x = i as f64 / SR as f64;
                let e = (std::f64::consts::PI * i as f64 / m as f64).sin().powf(0.5) as f32;
                let mut s = 0.0;
                for k in 1..18 {
                    s += (std::f64::consts::TAU * f * k as f64 * x).sin() as f32 / k as f32
                }
                // (a consonant in front)
                let hiss = if i < m / 6 { r.f() * 0.5 } else { 0.0 };
                v[a + i] += (s * 0.6 + hiss) * e * g;
            }
            t += len + 0.05 + 0.2 * r.f().abs() as f64;
        }
        v.iter_mut().for_each(|x| *x += 0.002 * r.f());
        v
    }
    fn clap(v: &mut [f32], at: usize, gain: f32, seed: u64) {
        let mut r = Rng(seed);
        for i in 0..SR as usize / 4 {
            let t = i as f32 / SR as f32;
            if let Some(x) = v.get_mut(at + i) {
                *x += gain * r.f() * ((-t / 0.008).exp() + 0.08 * (-t / 0.05).exp())
            }
        }
    }
    #[test]
    fn a_clap_is_found_to_the_sample() {
        for (seed, gain) in [(1u64, 0.9), (2, 0.6), (3, 0.4), (4, 0.9), (5, 0.5)] {
            let mut v = speech(20.0, seed);
            // (they say what it is and are silent: then it claps)
            let at = 7 * SR as usize + 1234 * seed as usize;
            v[at - SR as usize / 3..at + SR as usize / 2].iter_mut().for_each(|x| *x *= 0.02);
            clap(&mut v, at, gain, seed + 70);
            let c = claps(&v, SR, 0, v.len() as i64);
            assert!(!c.is_empty() && (c[0].at - at as i64).abs() <= 12, "{seed}: {at}, {:?}", &c[..c.len().min(3)]);
            assert!(c.get(1).is_none_or(|x| x.sure < 0.6 * c[0].sure), "{seed}: {c:?}");
        }
    }
    #[test]
    fn speech_a_thump_and_a_tone_are_none() {
        let v = speech(30.0, 9);
        let c = claps(&v, SR, 0, v.len() as i64);
        assert!(c.iter().all(|c| c.sure < 0.5), "{c:?}");
        // a door, a beep
        let mut v = vec![0f32; 5 * SR as usize];
        for i in 0..SR as usize / 2 {
            let t = i as f32 / SR as f32;
            v[SR as usize + i] += 0.8 * (t * 60.0 * 6.28).sin() * (-t / 0.1).exp();
            v[3 * SR as usize + i] += 0.5 * (t * 1000.0 * 6.28).sin();
        }
        assert!(claps(&v, SR, 0, v.len() as i64).is_empty());
        // a knock that begins as suddenly, deep; a spray can: it begins as suddenly, and goes on
        let mut r = Rng(3);
        let mut v = vec![0f32; 4 * SR as usize];
        for i in 0..SR as usize / 2 {
            let t = i as f32 / SR as f32;
            v[SR as usize + i] += 0.8 * (t * 90.0 * 6.28).cos() * (-t / 0.02).exp();
        }
        let c = claps(&v, SR, 0, v.len() as i64);
        assert!(c.is_empty(), "a knock: {c:?}");
        let mut v = vec![0f32; 4 * SR as usize];
        v[SR as usize..2 * SR as usize].iter_mut().enumerate().for_each(|(i, x)| *x = 0.3 * r.f() * (1.0 + 2.0 * (-(i as f32) / 150.0).exp()));
        let c = claps(&v, SR, 0, v.len() as i64);
        assert!(c.is_empty(), "it goes on: {c:?}");
        assert!(claps(&Vec::<f32>::new(), SR, 0, 99).is_empty() && claps(&vec![0f32; 48_000], SR, 0, 48_000).is_empty());
    }
}
