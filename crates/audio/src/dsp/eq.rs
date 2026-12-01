//! Parametric equalizer exactly as described by the `track_audio` schema (six bands; types off, low cut, low shelf, bell, high shelf,
//! high cut, notch). Cut bands have no gain, so their gain field selects the slope: 0 = 12 dB/oct, otherwise |gain| rounded to
//! 6, 12, 18 or 24 dB/oct; Q shapes the corner (0.71 = Butterworth).
use super::biquad::{self as bq, Biquad, Coefs, cascade};
use super::block::Block;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BandKind {
    #[default]
    Off,
    LowCut,
    LowShelf,
    Bell,
    HighShelf,
    HighCut,
    Notch,
    /// Unity at the centre (filter effect only, not part of the strip schema).
    BandPass,
}
impl BandKind {
    pub fn from_name(s: &str) -> BandKind {
        use BandKind::*;
        match s {
            "low_cut" | "high_pass" | "highpass" | "hp" => LowCut,
            "low_shelf" => LowShelf,
            "bell" | "peak" | "peaking" => Bell,
            "high_shelf" => HighShelf,
            "high_cut" | "low_pass" | "lowpass" | "lp" => HighCut,
            "notch" | "band_stop" | "band_reject" => Notch,
            "band_pass" | "bandpass" | "bp" => BandPass,
            _ => Off,
        }
    }
    pub fn from_index(i: i32) -> BandKind {
        use BandKind::*;
        match i {
            1 => LowCut,
            2 => LowShelf,
            3 => Bell,
            4 => HighShelf,
            5 => HighCut,
            6 => Notch,
            _ => Off,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub kind: BandKind,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}
impl Default for Band {
    fn default() -> Self {
        Band { kind: BandKind::Off, freq: 1000.0, gain: 0.0, q: 0.71 }
    }
}
/// Filter order (6 dB/oct each) of a cut band.
pub fn cut_order(gain: f32) -> usize {
    let g = gain.abs();
    if g < 3.0 { 2 } else { ((g / 6.0).round() as usize).clamp(1, 4) }
}
impl Band {
    /// Structure of the band: changing it needs a crossfade, everything else can glide.
    fn shape(&self) -> (BandKind, u8) {
        match self.kind {
            BandKind::LowCut | BandKind::HighCut => (self.kind, cut_order(self.gain) as u8),
            k => (k, 0),
        }
    }
    fn audible(&self) -> bool {
        match self.kind {
            BandKind::Off => false,
            BandKind::LowCut | BandKind::HighCut | BandKind::Notch | BandKind::BandPass => true,
            _ => self.gain.abs() >= 1e-3,
        }
    }
    /// Second order sections of this band (at most two).
    pub fn sections(&self, rate: f64) -> ([Coefs; 2], usize) {
        let (f, q) = (self.freq as f64, (self.q as f64).max(0.05));
        // keep the poles in place at 0 dB so that a gain can glide away from neutral
        let g = if self.gain.abs() < 1e-3 { 1e-3 } else { self.gain as f64 };
        let one = |c: Coefs| ([c, Coefs::ID], 1);
        let cut = |order: usize, p1: fn(f64, f64) -> Coefs, p2: fn(f64, f64, f64) -> Coefs| {
            let k = q / std::f64::consts::FRAC_1_SQRT_2;
            match order {
                1 => ([p1(rate, f), Coefs::ID], 1),
                2 => ([p2(rate, f, q), Coefs::ID], 1),
                3 => ([p1(rate, f), p2(rate, f, k)], 2),
                _ => ([p2(rate, f, 0.541_196_1), p2(rate, f, 1.306_563 * k)], 2),
            }
        };
        match self.kind {
            BandKind::Off => ([Coefs::ID; 2], 0),
            BandKind::LowCut => cut(cut_order(self.gain), bq::highpass1, bq::highpass),
            BandKind::HighCut => cut(cut_order(self.gain), bq::lowpass1, bq::lowpass),
            BandKind::LowShelf => one(bq::low_shelf(rate, f, q, g)),
            BandKind::Bell => one(bq::bell(rate, f, q, g)),
            BandKind::HighShelf => one(bq::high_shelf(rate, f, q, g)),
            BandKind::Notch => one(bq::notch(rate, f, q)),
            BandKind::BandPass => one(bq::bandpass(rate, f, q)),
        }
    }
    pub fn mag_db(&self, freq: f64, rate: f64) -> f64 {
        if !self.audible() {
            return 0.0;
        }
        let (c, n) = self.sections(rate);
        c[..n].iter().map(|c| c.mag_db(freq, rate)).sum()
    }
}
/// Response of a whole equalizer in dB (for drawing curves in the UI).
pub fn response_db(bands: &[Band], freq: f64, rate: f64) -> f64 {
    bands.iter().map(|b| b.mag_db(freq, rate)).sum()
}

#[derive(Clone)]
struct Bank<const B: usize> {
    bands: [Band; B],
    sec: [[Biquad; 2]; B],
}
impl<const B: usize> Bank<B> {
    fn new(bands: &[Band; B], rate: f64) -> Self {
        let sec = std::array::from_fn(|i| {
            let (c, _) = bands[i].sections(rate);
            [Biquad::new(c[0]), Biquad::new(c[1])]
        });
        Bank { bands: *bands, sec }
    }
    /// Sections always run in band order: their memories belong to the signal at their place in the chain.
    fn process(&mut self, to: &[Band; B], rate: f64, b: &mut Block) {
        let mut list: [(usize, usize); 24] = [(0, 0); 24];
        let mut n = 0;
        for i in 0..B {
            let (old, new) = (self.bands[i], to[i]);
            if !old.audible() && !new.audible() {
                // inaudible: forget the memory, keep the coefficients current for a later glide
                if old != new {
                    let (c, _) = new.sections(rate);
                    self.sec[i] = [Biquad::new(c[0]), Biquad::new(c[1])];
                    self.bands[i] = new;
                }
                continue;
            }
            let (c, k) = new.sections_if(old != new, rate, &self.sec[i]);
            if old != new {
                self.flush(&list[..n], b);
                n = 0;
                for s in 0..k {
                    self.sec[i][s].process_to(c[s], b);
                }
                self.bands[i] = new;
                if !new.audible() {
                    self.sec[i].iter_mut().for_each(Biquad::reset);
                }
                continue;
            }
            for s in 0..k {
                list[n] = (i, s);
                n += 1;
            }
        }
        self.flush(&list[..n], b);
    }
    fn flush(&mut self, list: &[(usize, usize)], b: &mut Block) {
        if list.is_empty() {
            return;
        }
        let mut run = [Biquad::default(); 24];
        for (r, (i, s)) in run.iter_mut().zip(list) {
            *r = self.sec[*i][*s];
        }
        cascade(&mut run[..list.len()], b);
        for (r, (i, s)) in run.iter().zip(list) {
            self.sec[*i][*s] = *r;
        }
    }
}
impl Band {
    fn sections_if(&self, changed: bool, rate: f64, cur: &[Biquad; 2]) -> ([Coefs; 2], usize) {
        if changed {
            return self.sections(rate);
        }
        let n = match self.kind {
            BandKind::Off => 0,
            BandKind::LowCut | BandKind::HighCut if cut_order(self.gain) > 2 => 2,
            _ => 1,
        };
        ([cur[0].c, cur[1].c], n)
    }
}

/// Number of quanta of the crossfade used for structural changes (about 10 ms).
const XF: u32 = 8;
#[derive(Clone)]
pub struct Eq<const B: usize> {
    rate: f64,
    cur: Bank<B>,
    next: Bank<B>,
    /// Remaining crossfade quanta.
    xf: u32,
}
impl<const B: usize> Eq<B> {
    pub fn new(rate: f64) -> Self {
        let off = [Band::default(); B];
        Eq { rate, cur: Bank::new(&off, rate), next: Bank::new(&off, rate), xf: 0 }
    }
    /// Forget all memory and jump to these settings.
    pub fn reset(&mut self, bands: &[Band; B], on: bool) {
        let b = if on { *bands } else { [Band::default(); B] };
        self.cur = Bank::new(&b, self.rate);
        self.xf = 0;
    }
    /// `bands` are this quantum's (already smoothed / automated) settings.
    pub fn process(&mut self, bands: &[Band; B], on: bool, b: &mut Block) {
        let to = if on { *bands } else { [Band::default(); B] };
        if self.xf == 0 && (0..B).any(|i| to[i].shape() != self.cur.bands[i].shape()) {
            self.next = Bank::new(&to, self.rate);
            self.xf = XF;
        }
        if self.xf == 0 {
            self.cur.process(&to, self.rate, b);
            return;
        }
        let mut w = *b;
        let hold = self.cur.bands;
        self.cur.process(&hold, self.rate, b);
        let same = (0..B).all(|i| to[i].shape() == self.next.bands[i].shape());
        let aim = if same { to } else { self.next.bands };
        self.next.process(&aim, self.rate, &mut w);
        let k = 1.0 / XF as f32;
        let t = (XF - self.xf) as f32 * k;
        b.crossfade(&w, t, t + k);
        self.xf -= 1;
        if self.xf == 0 {
            std::mem::swap(&mut self.cur, &mut self.next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::Q;
    use crate::dsp::fft::RealFft;
    const SR: f64 = 48000.0;
    fn defaults() -> [Band; 6] {
        use BandKind::*;
        [
            (LowCut, 40.0, 0.71),
            (LowShelf, 120.0, 0.71),
            (Bell, 400.0, 1.0),
            (Bell, 2500.0, 1.0),
            (HighShelf, 8000.0, 0.71),
            (HighCut, 18000.0, 0.71),
        ]
        .map(|(kind, freq, q)| Band { kind, freq, gain: 0.0, q })
    }
    fn measure(bands: &[Band; 6]) -> Vec<f64> {
        let n = 1 << 15;
        let mut eq = Eq::<6>::new(SR);
        eq.reset(bands, true);
        let mut x = vec![0.0f32; n];
        for (k, c) in x.chunks_mut(Q).enumerate() {
            let mut b = Block::ZERO;
            if k == 0 {
                b.ch[0][0] = 1.0;
                b.ch[1][0] = 1.0;
            }
            eq.process(bands, true, &mut b);
            c.copy_from_slice(&b.ch[0]);
        }
        let mut f = RealFft::<f32>::new(n);
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&x, &mut re, &mut im);
        (0..=n / 2).map(|k| 10.0 * ((re[k] as f64).powi(2) + (im[k] as f64).powi(2)).max(1e-30).log10()).collect()
    }
    #[test]
    fn six_band_response_matches_analytic() {
        let mut b = defaults();
        for (i, g) in [(1, 5.0), (2, -7.5), (3, 3.0), (4, 8.0)] {
            b[i].gain = g;
        }
        for order in [0.0, -6.0, -12.0, -18.0, -24.0, 24.0] {
            b[0].gain = order;
            b[5].gain = order;
            let m = measure(&b);
            let bin = SR / 32768.0;
            for k in 14..(19000.0 / bin) as usize {
                let want = response_db(&b, k as f64 * bin, SR);
                if want > -60.0 {
                    assert!((m[k] - want).abs() < 0.05, "order {order} {} Hz: {} vs {want}", k as f64 * bin, m[k]);
                }
            }
        }
    }
    #[test]
    fn cut_slopes() {
        for (g, want) in [(-6.0, 6.0), (0.0, 12.0), (-12.0, 12.0), (18.0, 18.0), (-24.0, 24.0)] {
            let b = Band { kind: BandKind::LowCut, freq: 400.0, gain: g, q: std::f32::consts::FRAC_1_SQRT_2 };
            let slope = b.mag_db(40.0, SR) - b.mag_db(20.0, SR);
            assert!((slope - want).abs() < 0.1, "{g}: {slope}");
            assert!((b.mag_db(400.0, SR) + 3.01).abs() < 0.05, "corner {}", b.mag_db(400.0, SR));
        }
    }
    #[test]
    fn neutral_is_bit_transparent_and_toggle_is_smooth() {
        let mut b = defaults();
        b[0].kind = BandKind::Off;
        b[5].kind = BandKind::Off;
        let mut eq = Eq::<6>::new(SR);
        eq.reset(&b, true);
        let mut blk = Block::ZERO;
        for i in 0..Q {
            blk.ch[0][i] = (i as f32 * 0.1).sin();
        }
        let before = blk;
        eq.process(&b, true, &mut blk);
        assert_eq!(before.ch, blk.ch);
        // toggling a +12 dB low shelf on and off on a 60 Hz tone
        let mut b = defaults();
        b[1].gain = 12.0;
        let (mut last, mut step) = (0.0f32, 0.0f32);
        for k in 0..400 {
            let mut blk = Block::ZERO;
            for i in 0..Q {
                blk.ch[0][i] = 0.2 * (2.0 * std::f64::consts::PI * 60.0 * (k * Q + i) as f64 / SR).sin() as f32;
            }
            eq.process(&b, k % 50 < 25, &mut blk);
            for x in blk.ch[0] {
                step = step.max((x - last).abs());
                last = x;
            }
        }
        assert!(step < 0.2 * 4.2 * 2.0 * 3.15 * 60.0 / 48000.0 * 1.5, "{step}");
    }
}
