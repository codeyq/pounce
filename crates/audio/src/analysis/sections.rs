//! Parts of a song (verse, chorus, bridge): where what is played changes for longer, and which parts sound alike.
use super::retime::{distance, features};
use super::rhythm::BeatGrid;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Section {
    pub start: i64,
    pub end: i64,
    /// 0 = A, 1 = B, ...: parts with the same number sound alike.
    pub label: u8,
}
/// Bars on either side that are compared.
const SPAN: usize = 4;
/// Sections of a song (mono), on its bars. One section when nothing changes.
pub fn sections(x: &[f32], rate: u32, g: &BeatGrid) -> Vec<Section> {
    let len = x.len() as i64;
    let mut bars: Vec<i64> = g.beats.iter().zip(&g.bar).filter(|b| *b.1 == 0).map(|b| *b.0).collect();
    if bars.first().is_none_or(|b| *b > 0) {
        bars.insert(0, 0);
    }
    bars.push(len);
    bars.dedup();
    let n = bars.len() - 1;
    let whole = vec![Section { start: 0, end: len, label: 0 }];
    if n < 2 * SPAN {
        return whole;
    }
    let f = features(x, rate, &bars);
    // how much what follows a bar line differs from what was before it, less how much either differs from itself
    let pair = |a: &dyn Fn(usize) -> usize, b: &dyn Fn(usize) -> usize| -> f32 { (0..SPAN).flat_map(|i| (0..SPAN).map(move |j| (i, j))).map(|(i, j)| distance(&f[a(i)], &f[b(j)])).sum::<f32>() / (SPAN * SPAN) as f32 };
    let nov: Vec<f32> = (0..=n)
        .map(|k| {
            if k < SPAN || k + SPAN > n {
                return 0.0;
            }
            let (before, after) = (|i: usize| k - SPAN + i, |i: usize| k + i);
            (pair(&before, &after) - 0.5 * (pair(&before, &before) + pair(&after, &after))).max(0.0)
        })
        .collect();
    let top = nov.iter().fold(0.0f32, |m, v| m.max(*v));
    if top < 0.04 {
        return whole;
    }
    let mean = nov.iter().sum::<f32>() / nov.len() as f32;
    let mut cuts: Vec<usize> = vec![0];
    for k in SPAN..=n - SPAN {
        let (a, b) = (k.saturating_sub(SPAN - 1), (k + SPAN).min(nov.len()));
        if nov[k] > (2.0 * mean).max(0.3 * top) && nov[a..b].iter().all(|v| *v <= nov[k]) && k - cuts.last().copied().unwrap_or(0) >= SPAN {
            cuts.push(k);
        }
    }
    cuts.push(n);
    // parts that sound alike get the same letter: compared by the bars in them
    let mut out: Vec<Section> = vec![];
    let mut kinds: Vec<(usize, usize)> = vec![];
    for w in cuts.windows(2) {
        let alike = |k: &(usize, usize)| -> f32 {
            let (mut s, mut c) = (0.0, 0);
            for i in (w[0]..w[1]).take(16) {
                let best = (k.0..k.1).map(|j| distance(&f[i], &f[j])).fold(f32::MAX, f32::min);
                s += best;
                c += 1;
            }
            s / c.max(1) as f32
        };
        let best = kinds.iter().enumerate().map(|(i, k)| (i, alike(k))).min_by(|a, b| a.1.total_cmp(&b.1));
        let label = match best.filter(|b| b.1 < 0.5 * top) {
            Some((i, _)) => i,
            None => {
                kinds.push((w[0], w[1]));
                kinds.len() - 1
            }
        };
        out.push(Section { start: bars[w[0]], end: bars[w[1]], label: label.min(25) as u8 });
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    const SR: u32 = 48000;
    #[test]
    fn verse_and_chorus_are_told_apart() {
        // 8 bars each of 2 s: verse (low pad), chorus (bright pad), verse, chorus
        let n = SR as usize * 64;
        let mut r = crate::dsp::math::Rng(3);
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / SR as f64;
                let into = t % 0.5;
                let chorus = (t / 16.0) as usize % 2 == 1;
                let notes: &[f64] = if chorus { &[440.0, 554.4, 659.3, 1318.5, 2637.0] } else { &[110.0, 138.6, 164.8] };
                let pad: f64 = notes.iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() * 0.04;
                let kick = (2.0 * std::f64::consts::PI * (50.0 + 80.0 * (-into * 30.0).exp()) * into).sin() * (-into * 14.0).exp() * if (t / 0.5) as usize % 4 == 0 { 0.6 } else { 0.4 };
                let hat = if t % 0.25 < 0.02 { r.gauss() as f64 * 0.06 } else { 0.0 };
                (pad + kick + hat) as f32
            })
            .collect();
        let g = super::super::rhythm::beats(&x, SR).unwrap();
        let s = sections(&x, SR, &g);
        assert_eq!(s.iter().map(|s| s.label).collect::<Vec<_>>(), [0, 1, 0, 1], "{s:?}");
        for (k, p) in s.iter().skip(1).enumerate() {
            let want = 16.0 * (k + 1) as f64;
            assert!((p.start as f64 / SR as f64 - want).abs() < 0.6, "{p:?} {want}");
        }
        assert!(s[0].start == 0 && s[3].end == n as i64 && s.windows(2).all(|w| w[0].end == w[1].start));
        // a steady loop is one part
        let y: Vec<f32> = x[..SR as usize * 14].to_vec();
        let g = super::super::rhythm::beats(&y, SR).unwrap();
        assert_eq!(sections(&y, SR, &g).len(), 1);
    }
}
