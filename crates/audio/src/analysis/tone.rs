//! What a recording sounds like, for matching one to another: its spectrum in thirds of an octave while somebody speaks (or something plays), and what there is in
//! its pauses.
use super::activity;
use crate::dsp::biquad::{Coefs, bell};
use crate::dsp::fft::RealFft;
use crate::dsp::math::hann;
use crate::fx::{NoiseProfile, learn_noise_profile};

/// Thirds of an octave, 20 Hz to 20 kHz (IEC 61260-1, base ten: 1000 Hz times a power of 10^(1/10)).
pub const THIRDS: usize = 31;
pub fn third(i: usize) -> f64 {
    1000.0 * 10f64.powf((i as f64 - 17.0) / 10.0)
}
/// The bands that are looked at when two are compared: 63 Hz to 12.5 kHz. Below and above there is little of a voice.
pub const HEARD: std::ops::RangeInclusive<usize> = 5..=28;
#[derive(Clone, Debug)]
pub struct Tone {
    /// Level of every third in dB, of what is no pause.
    pub bands: [f32; THIRDS],
    /// The same of the pauses, and as a profile; none: there are none of them (a third of a second together).
    pub rest: Option<([f32; THIRDS], NoiseProfile)>,
    /// Seconds of either.
    pub active_s: f64,
    pub rest_s: f64,
}
/// Power per third of the windows that lie in `spans` (frames).
fn thirds(x: &[[f32; 2]], rate: u32, spans: &[(usize, usize)]) -> Option<[f32; THIRDS]> {
    const N: usize = 8192;
    let mut f = RealFft::<f32>::new(N);
    let win: Vec<f32> = (0..N).map(|i| hann(i, N) as f32).collect();
    let (mut buf, mut re, mut im) = (vec![0.0; N], vec![0.0; N / 2 + 1], vec![0.0; N / 2 + 1]);
    let mut sum = vec![0f64; N / 2 + 1];
    let mut n = 0;
    for (a, b) in spans {
        // (a short one is looked at alone, with silence around it)
        let mut at = *a;
        loop {
            let end = (at + N).min(*b);
            if end <= at + 1024 {
                break;
            }
            for c in 0..2 {
                buf.fill(0.0);
                for (i, v) in x[at..end].iter().enumerate() {
                    buf[i] = v[c] * win[i];
                }
                f.forward(&buf, &mut re, &mut im);
                sum.iter_mut().zip(re.iter().zip(&im)).for_each(|(s, (a, b))| *s += (*a * *a + *b * *b) as f64);
            }
            n += 1;
            if end == *b {
                break;
            }
            at += N / 2;
        }
    }
    if n == 0 {
        return None;
    }
    // (a line of full scale is 0 dB)
    let g = (4.0 / N as f64).powi(2) / n as f64 / 2.0;
    let bin = rate as f64 / N as f64;
    Some(std::array::from_fn(|i| {
        let (lo, hi) = (third(i) * 10f64.powf(-0.05) / bin, third(i) * 10f64.powf(0.05) / bin);
        // lines that lie half inside count half
        let mut p = 0.0;
        for (k, v) in sum.iter().enumerate().skip(1) {
            let (a, b) = (k as f64 - 0.5, k as f64 + 0.5);
            p += v * (b.min(hi) - a.max(lo)).max(0.0);
        }
        (10.0 * (p * g).max(1e-13).log10()) as f32
    }))
}
/// `x`: interleaved stereo.
pub fn describe(x: &[f32], rate: u32) -> Option<Tone> {
    let x = x.as_chunks::<2>().0;
    if x.len() < 8192 {
        return None;
    }
    let mono: Vec<f32> = x.iter().map(|f| 0.5 * (f[0] + f[1])).collect();
    let (spans, _) = activity::silence_map(&mono, rate, None, 0.2);
    // a little inside of a pause: a word does not end at once
    let edge = (0.06 * rate as f64) as usize;
    let at = |s: f64| ((s * rate as f64) as usize).min(x.len());
    let rest: Vec<(usize, usize)> = spans.iter().map(|s| (at(s.start as f64 / rate as f64) + edge, at(s.end as f64 / rate as f64).saturating_sub(edge))).filter(|s| s.1 > s.0 + 1024).collect();
    let mut active = vec![];
    let mut from = 0;
    for s in &spans {
        active.push((from, s.start as usize));
        from = s.end as usize;
    }
    active.push((from, x.len()));
    active.retain(|s| s.1 > s.0);
    let secs = |v: &[(usize, usize)]| v.iter().map(|s| s.1 - s.0).sum::<usize>() as f64 / rate as f64;
    let bands = thirds(x, rate, &active).or_else(|| thirds(x, rate, &[(0, x.len())]))?;
    let quiet: Vec<f32> = rest.iter().flat_map(|s| &x[s.0..s.1]).flatten().copied().collect();
    let pause = learn_noise_profile(&quiet, rate).and_then(|p| Some((thirds(x, rate, &rest)?, p)));
    Some(Tone { bands, rest: pause, active_s: secs(&active), rest_s: secs(&rest) })
}
/// Mean distance of two spectra in dB, whatever their levels are.
pub fn distance(a: &[f32; THIRDS], b: &[f32; THIRDS]) -> f32 {
    let d: Vec<f32> = HEARD.map(|i| a[i] - b[i]).collect();
    let m = d.iter().sum::<f32>() / d.len() as f32;
    d.iter().map(|v| (v - m).abs()).sum::<f32>() / d.len() as f32
}
/// The same with their levels.
pub fn apart(a: &[f32; THIRDS], b: &[f32; THIRDS]) -> f32 {
    HEARD.map(|i| (a[i] - b[i]).abs()).sum::<f32>() / HEARD.count() as f32
}
/// Most that a third is raised or lowered.
pub const MOST: f32 = 18.0;
/// What makes `from` like `to`, in dB per third, with the level of the whole left as it is. Where one of them has nothing nothing is asked for.
pub fn curve(from: &[f32; THIRDS], to: &[f32; THIRDS]) -> [f32; THIRDS] {
    let top = |v: &[f32; THIRDS]| v.iter().copied().fold(f32::MIN, f32::max);
    let (a, b) = (top(from), top(to));
    let there = |i: usize| from[i] > a - 70.0 && to[i] > b - 70.0 && HEARD.contains(&i);
    let d: Vec<f32> = (0..THIRDS).filter(|i| there(*i)).map(|i| to[i] - from[i]).collect();
    if d.is_empty() {
        return [0.0; THIRDS];
    }
    let m = d.iter().sum::<f32>() / d.len() as f32;
    let mut out: [f32; THIRDS] = std::array::from_fn(|i| if there(i) { (to[i] - from[i] - m).clamp(-MOST, MOST) } else { 0.0 });
    // beside what is compared it goes back to nothing
    let (lo, hi) = (*HEARD.start(), *HEARD.end());
    for i in 0..lo {
        out[lo - 1 - i] = out[lo] * 0.5f32.powi(i as i32 + 1);
    }
    for i in hi + 1..THIRDS {
        out[i] = out[hi] * 0.5f32.powi((i - hi) as i32);
    }
    out
}
pub fn curve_text(c: &[f32; THIRDS]) -> String {
    pn_base::base64_encode(&c.map(|d| ((d.clamp(-24.0, 24.0) + 24.0) * 5.0).round() as u8))
}
pub fn curve_from(s: &str) -> Option<[f32; THIRDS]> {
    let b = pn_base::base64_decode(s.trim()).ok()?;
    (b.len() == THIRDS).then(|| std::array::from_fn(|i| b[i] as f32 / 5.0 - 24.0))
}
/// One bell per third; half a third away from its middle it has about half of its gain.
pub fn bell_of(i: usize, rate: f64, gain: f64) -> Coefs {
    if third(i) > 0.45 * rate { Coefs::ID } else { bell(rate, third(i), 4.318, gain) }
}
/// Gains of the bells that together make a curve: each reaches into its neighbours.
pub fn gains(want: &[f32; THIRDS], rate: f64) -> [f64; THIRDS] {
    let n = (0..THIRDS).filter(|i| third(*i) < 0.45 * rate).count();
    // what a bell of six decibels does at the middle of every third, per decibel
    let m: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| bell_of(j, rate, 6.0).mag_db(third(i), rate) / 6.0).collect()).collect();
    let solve = |b: &[f64]| -> Vec<f64> {
        let mut a: Vec<Vec<f64>> = m.iter().zip(b).map(|(r, b)| r.iter().copied().chain([*b]).collect()).collect();
        for k in 0..n {
            let p = (k..n).max_by(|x, y| a[*x][k].abs().total_cmp(&a[*y][k].abs())).unwrap_or(k);
            a.swap(k, p);
            for r in k + 1..n {
                let f = a[r][k] / a[k][k];
                for c in k..=n {
                    a[r][c] -= f * a[k][c];
                }
            }
        }
        let mut x = vec![0.0; n];
        for k in (0..n).rev() {
            x[k] = (a[k][n] - (k + 1..n).map(|c| a[k][c] * x[c]).sum::<f64>()) / a[k][k];
        }
        x
    };
    let want: Vec<f64> = want[..n].iter().map(|v| *v as f64).collect();
    let mut g = solve(&want);
    // a bell of another gain is not one of six scaled: what is missing is added
    for _ in 0..4 {
        let is = |i: usize| (0..n).map(|j| bell_of(j, rate, g[j]).mag_db(third(i), rate)).sum::<f64>();
        let left: Vec<f64> = (0..n).map(|i| want[i] - is(i)).collect();
        g.iter_mut().zip(solve(&left)).for_each(|(g, d)| *g = (*g + d).clamp(-30.0, 30.0));
    }
    std::array::from_fn(|i| g.get(i).copied().unwrap_or(0.0))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bells_make_the_curve() {
        let want: [f32; THIRDS] = std::array::from_fn(|i| [0.0, 6.0, -4.0, 11.0, -9.0, 2.0, 2.5][i * 5 % 7]);
        for rate in [44100.0, 48000.0, 96000.0] {
            let g = gains(&want, rate);
            for (i, w) in want.iter().enumerate().filter(|x| third(x.0) < 0.45 * rate) {
                let is: f64 = (0..THIRDS).map(|j| bell_of(j, rate, g[j]).mag_db(third(i), rate)).sum();
                assert!((is - *w as f64).abs() < 0.1, "{rate} {i}: {is} of {w}");
            }
        }
        assert_eq!(curve_from(&curve_text(&want)).map(|c| c.map(|v| (v * 5.0).round())), Some(want.map(|v| (v * 5.0).round())));
    }
}
