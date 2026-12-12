//! The key of music: how much it holds of each of the twelve notes (a chroma of its spectrum from 110 Hz to 2 kHz), compared with what a piece in each of
//! the 24 major and minor keys holds most: the notes of its scale, those of its first chord more, its first note most. Keys of the same notes (C minor and
//! E flat major) are told apart by little more than these weights: `confidence` says how plainly.
use crate::dsp::fft::RealFft;

pub const NAMES: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// 0 is C.
    pub tonic: u8,
    pub minor: bool,
    /// How much more like it the music is than like the next key: 0 to 1.
    pub confidence: f32,
}
impl Key {
    pub fn name(&self) -> String {
        format!("{} {}", NAMES[self.tonic as usize], if self.minor { "minor" } else { "major" })
    }
}
/// What a key holds, from its first note.
fn holds(minor: bool) -> [f64; 12] {
    let (scale, chord): (&[usize], [usize; 3]) = if minor { (&[0, 2, 3, 5, 7, 8, 10], [0, 3, 7]) } else { (&[0, 2, 4, 5, 7, 9, 11], [0, 4, 7]) };
    let mut t = [0.0; 12];
    scale.iter().for_each(|i| t[*i] = 1.0);
    chord.iter().for_each(|i| t[*i] += 1.0);
    t[0] += 0.5;
    // (minor music raises its seventh before it comes home)
    if minor {
        t[11] = 0.5
    }
    t
}
/// How much of each note there is (C first), of mono sound.
pub fn chroma(x: &[f32], rate: u32) -> Option<[f64; 12]> {
    // long enough that the notes of 110 Hz, some 6.5 Hz apart, lie on bins of their own
    let n = (16384 * rate as usize / 48000).next_power_of_two();
    if x.len() < n {
        return None;
    }
    let mut f = RealFft::<f32>::new(n);
    let win: Vec<f32> = (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32).collect();
    let (mut buf, mut re, mut im) = (vec![0.0; n], vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
    let hz = rate as f64 / n as f64;
    let (lo, hi) = ((110.0 / hz).ceil() as usize, ((2000.0 / hz) as usize).min(n / 2));
    // the note of each bin, and how near it lies to it
    let notes: Vec<(usize, f64)> = (lo..=hi)
        .map(|b| {
            let m = 69.0 + 12.0 * (b as f64 * hz / 440.0).log2();
            ((m.round() as i64).rem_euclid(12) as usize, 1.0 - 2.0 * (m - m.round()).abs())
        })
        .collect();
    let mut c = [0.0f64; 12];
    let mut at = 0;
    while at + n <= x.len() {
        buf.iter_mut().zip(&x[at..at + n]).zip(&win).for_each(|((b, v), w)| *b = v * w);
        f.forward(&buf, &mut re, &mut im);
        for (b, (note, near)) in (lo..=hi).zip(&notes) {
            // (loudness, not power: a loud bass does not hide the rest)
            c[*note] += near * ((re[b] * re[b] + im[b] * im[b]) as f64).sqrt();
        }
        at += n / 2;
    }
    (c.iter().sum::<f64>() > 1e-6).then_some(c)
}
fn alike(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let (ma, mb) = (a.iter().sum::<f64>() / 12.0, b.iter().sum::<f64>() / 12.0);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let (x, y) = (a[i] - ma, b[i] - mb);
        (ab, aa, bb) = (ab + x * y, aa + x * x, bb + y * y);
    }
    ab / (aa * bb).sqrt().max(1e-12)
}
/// The key of mono music; None where there is too little of it or no key stands out.
pub fn key(x: &[f32], rate: u32) -> Option<Key> {
    let c = chroma(x, rate)?;
    let mut all: Vec<(f64, u8, bool)> = vec![];
    for minor in [false, true] {
        let t = holds(minor);
        for tonic in 0..12u8 {
            let turned: [f64; 12] = std::array::from_fn(|i| t[(i + 12 - tonic as usize) % 12]);
            all.push((alike(&c, &turned), tonic, minor));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, next) = (all[0], all[1]);
    (best.0 > 0.3).then(|| Key { tonic: best.1, minor: best.2, confidence: ((best.0 - next.0) / (1.0 - next.0).max(1e-6)).clamp(0.0, 1.0) as f32 })
}
