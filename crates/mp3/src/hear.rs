//! How much noise a band may have: the energy of its lines, spread over its neighbours, less what a tone asks for more than noise does, and never less than
//! what is heard in silence. The shape of the spread and the offsets are the usual ones of the literature (Schroeder 1979, Johnston 1988; Terhardt's curve of
//! the threshold in silence).

/// Full scale is as loud as this, dB of sound pressure.
const FULL: f64 = 96.0;

pub struct Bands {
    /// Begin and width, in the order of the stream. Of short blocks three in a row, one of each window.
    pub at: Vec<(usize, usize)>,
    bark: Vec<f64>,
    silence: Vec<f32>,
    /// What a band takes from another of the same window: [from][to].
    spread: Vec<Vec<f32>>,
    short: bool,
}
fn bark(f: f64) -> f64 {
    13.0 * (0.00076 * f).atan() + 3.5 * (f / 7500.0).powi(2).atan()
}
fn silence(f: f64) -> f64 {
    let k = (f / 1000.0).max(0.02);
    3.64 * k.powf(-0.8) - 6.5 * (-0.6 * (k - 3.3).powi(2)).exp() + 0.001 * k.powi(4)
}
impl Bands {
    pub fn new(widths: &[u8], rate: u32, short: bool) -> Bands {
        let lines = if short { 192.0 } else { 576.0 };
        let hz = |l: f64| l / lines * rate as f64 / 2.0;
        let (mut at, mut z, mut quiet, mut p) = (vec![], vec![], vec![], 0usize);
        for w in widths {
            let w = *w as usize;
            let (a, b) = (hz(p as f64), hz((p + w) as f64));
            z.push(bark((a + b) / 2.0));
            let least = (0..=8).map(|k| silence(a + (b - a) * k as f64 / 8.0)).fold(f64::INFINITY, f64::min);
            quiet.push((w as f64 * 10f64.powf((least.min(80.0) - 6.0 - FULL) / 10.0)) as f32);
            for k in 0..if short { 3 } else { 1 } {
                at.push(if short { (3 * p + k * w, w) } else { (p, w) })
            }
            p += w;
        }
        let spread = z
            .iter()
            .map(|from| {
                let s: Vec<f64> = z.iter().map(|to| 10f64.powf(-(if to > from { 15.0 * (to - from) } else { 27.0 * (from - to) }) / 10.0)).collect();
                s.iter().map(|x| *x as f32).collect()
            })
            .collect();
        Bands { at, bark: z, silence: quiet, spread, short }
    }
    /// Energy and allowed noise of every band.
    pub fn masking(&self, x: &[f32; 576]) -> (Vec<f32>, Vec<f32>) {
        let energy: Vec<f32> = self.at.iter().map(|(a, n)| x[*a..a + n].iter().map(|v| v * v).sum()).collect();
        let windows = if self.short { 3 } else { 1 };
        let n = self.at.len() / windows;
        let mut allowed = vec![0f32; self.at.len()];
        for w in 0..windows {
            for b in 0..n {
                let all: f32 = (0..n).map(|a| energy[a * windows + w] * self.spread[a][b]).sum();
                let (at, len) = self.at[b * windows + w];
                let tone = if self.short { 0.3 } else { tonal(x, at, len) };
                let offset = tone * (14.5 + self.bark[b] as f32) + (1.0 - tone) * 6.0;
                allowed[b * windows + w] = (all * 10f32.powf(-offset / 10.0)).max(self.silence[b]);
            }
        }
        (energy, allowed)
    }
}
/// 1: a tone, 0: noise. Of the flatness of a spectrum that does not depend on the phase as the lines of the transform do.
fn tonal(x: &[f32; 576], at: usize, n: usize) -> f32 {
    // (a band of four lines says little: its neighbours are looked at as well)
    let (a, b) = if n < 12 { ((at + n / 2).saturating_sub(6), (at + n / 2 + 6).min(576)) } else { (at, at + n) };
    let (mut log, mut sum) = (0f64, 0f64);
    for i in a..b {
        let d = if i == 0 || i == 575 { 0.0 } else { x[i + 1] - x[i - 1] };
        let p = (x[i] * x[i] + d * d) as f64 + 1e-16;
        log += p.ln();
        sum += p;
    }
    let n = (b - a) as f64;
    let flat = 10.0 * ((log / n).exp() / (sum / n)).log10();
    (flat / -18.0).clamp(0.0, 1.0) as f32
}
/// What the bands ask for, roughly in bits.
pub fn asked(energy: &[f32], allowed: &[f32], at: &[(usize, usize)]) -> f32 {
    energy.iter().zip(allowed).zip(at).map(|((e, a), (_, n))| if e > a { *n as f32 * 0.5 * (1.0 + e / a).log2() } else { 0.0 }).sum()
}
