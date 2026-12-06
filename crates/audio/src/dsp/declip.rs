//! What a recording cut off, made anew: the waveform that a linear predictor expects, where the excitation of the predictor is sparse and what was cut
//! off lay beyond the limit.
//!
//! Published methods: the samples that are missing and the predictor in turns (Janssen, Veldhuis, Vries, "Adaptive interpolation of discrete-time signals
//! that can be modeled as autoregressive processes", IEEE Trans. ASSP-34, 1986); a prediction error that is sparse, found by reweighted least squares, so
//! that the pulses of a voice do not spoil its resonances (Giacobello, Christensen, Murthi, Jensen, Moonen, "Sparse linear prediction and its applications
//! to speech processing", IEEE Trans. ASLP 20, 2012); consistency with the limit (Záviška, Rajmic, Ozerov, Rencker, "A survey and an extensive evaluation of
//! popular audio declipping methods", IEEE J-STSP 15, 2021). Nothing else is changed.

/// Order of the predictor.
const ORDER: usize = 40;
const K: usize = ORDER + 1;
const PASSES: usize = 9;
/// So little (of the power of what was made) is no change.
const STILL: f64 = 4e-4;
/// Of these in every pass, until nothing is within the limit any more.
const ROUNDS: usize = 4;
/// What equations with missing samples in them count for the predictor at first; with every pass twice as much, as what is missing becomes known.
const DOUBTFUL: f64 = 0.006;
/// Errors beyond this many deviations are pulses, and no part of what the predictor is made of.
const PULSE: f64 = 5.0;
/// The weight of an error e of deviation s in the interpolation: 1 / (1 + (e / 3s)²), so that large ones are let be.
const SOFT: f64 = 3.0;
/// Noise that the predictor is made for, against the sound: without it a sound without highs would have none to go by.
const FLOOR: f64 = 3e-8;

/// Rows in whole steps of eight, and columns of the normal equations: what the predictor reaches, with room for the rest of such a step.
const ROW: usize = K.next_multiple_of(8);
const COL: usize = K.next_multiple_of(8) + 8;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let ((ac, ar), (bc, br)) = (a[..n].as_chunks::<8>(), b[..n].as_chunks::<8>());
    let mut s = [0.0f64; 8];
    for (x, y) in ac.iter().zip(bc) {
        for k in 0..8 {
            s[k] = x[k].mul_add(y[k], s[k]);
        }
    }
    let t = [s[0] + s[4], s[1] + s[5], s[2] + s[6], s[3] + s[7]];
    ar.iter().zip(br).fold((t[0] + t[2]) + (t[1] + t[3]), |t, (x, y)| x.mul_add(*y, t))
}
#[inline(always)]
fn eight(v: &[f64], at: usize) -> &[f64; 8] {
    v[at..].first_chunk().unwrap_or(&[0.0; 8])
}
/// y += f x, in whole steps of eight, as many as `n` values need.
#[inline(always)]
fn add(y: &mut [f64], f: f64, x: &[f64], n: usize) {
    for (y, x) in y.as_chunks_mut::<8>().0.iter_mut().zip(x.as_chunks::<8>().0).take(n.div_ceil(8)) {
        for k in 0..8 {
            y[k] = f.mul_add(x[k], y[k]);
        }
    }
}
/// Products of neighbours, times f, of four places at once: the upper half of a square.
#[inline(always)]
fn squares(m: &mut [[f64; ROW]; K], f: [f64; 4], x: [&[f64; ROW]; 4]) {
    for (i, m) in m.iter_mut().enumerate() {
        let f: [f64; 4] = std::array::from_fn(|p| f[p] * x[p][i]);
        for s in i / 8..ROW / 8 {
            let o = 8 * s;
            let Some(m) = m[o..].first_chunk_mut::<8>() else { continue };
            let x = x.map(|x| eight(x, o));
            for k in 0..8 {
                m[k] = f[0].mul_add(x[0][k], f[1].mul_add(x[1][k], f[2].mul_add(x[2][k], f[3].mul_add(x[3][k], m[k]))));
            }
        }
    }
}
pub struct Declip {
    n: usize,
    /// The sound with what was made anew.
    pub y: Vec<f32>,
    w: Vec<f64>,
    back: Vec<f64>,
    /// Places that were cut off; whether they are held at the limit.
    at: Vec<usize>,
    held: Vec<bool>,
    /// By sample: the error of the predictor, its weight, whether a missing sample has a part in it, whether it is a pulse.
    e: Vec<f64>,
    weight: Vec<f64>,
    doubtful: Vec<bool>,
    pulse: Vec<bool>,
    sort: Vec<f64>,
    normal: Vec<[f64; COL]>,
    down: Vec<f64>,
    wide: Vec<usize>,
    band: Vec<[f64; COL]>,
    step: Vec<f64>,
}
impl Declip {
    /// For windows of `n` samples, of which at most half is made anew.
    pub fn new(n: usize) -> Declip {
        let z = || vec![0.0f64; n];
        Declip {
            n,
            y: vec![0.0; n],
            w: z(),
            back: vec![0.0; n + 1 + ROW],
            at: Vec::with_capacity(n),
            held: Vec::with_capacity(n),
            e: z(),
            weight: z(),
            doubtful: vec![false; n],
            pulse: vec![false; n],
            sort: Vec::with_capacity(n),
            normal: vec![[0.0; COL]; n / 2],
            down: vec![0.0; n / 2],
            wide: vec![0; n / 2],
            band: vec![[0.0; COL]; n / 2],
            step: vec![0.0; n / 2],
        }
    }
    /// Restores `x` into `self.y`; the number of samples that were made anew. `limit`: at least this loud is cut off.
    pub fn restore(&mut self, x: &[f32], limit: f32) -> usize {
        let n = self.n;
        self.y.copy_from_slice(x);
        self.at.clear();
        self.at.extend((ORDER..n - ORDER).filter(|i| x[*i].abs() >= limit));
        if self.at.is_empty() || self.at.len() > self.band.len() {
            return 0;
        }
        self.w.iter_mut().zip(x).for_each(|(w, x)| *w = *x as f64);
        self.held.clear();
        self.held.resize(self.at.len(), false);
        self.doubtful.fill(false);
        for i in &self.at {
            self.doubtful[*i..(*i + K).min(n)].fill(true);
        }
        self.pulse.fill(false);
        let mut low = DOUBTFUL;
        for _ in 0..PASSES {
            let Some(a) = self.predictor(low) else { break };
            low = (2.0 * low).min(1.0);
            let s = self.errors(&a);
            for (w, e) in self.weight.iter_mut().zip(&self.e) {
                let q = e / (SOFT * s);
                *w = 1.0 / (1.0 + q * q);
            }
            self.pulse.iter_mut().zip(&self.e).for_each(|(p, e)| *p = e.abs() >= PULSE * s);
            match self.interpolate(&a, x) {
                Some(way) if way > STILL => {}
                _ => break,
            }
        }
        for i in &self.at {
            let v = self.w[*i] as f32;
            if v.is_finite() {
                self.y[*i] = v;
            }
        }
        self.at.len()
    }
    /// The predictor of the window (covariance method), by the equations that count.
    fn predictor(&mut self, low: f64) -> Option<[f64; K]> {
        let n = self.n;
        // (backwards: w[t] is back[n - t])
        for (b, w) in self.back[1..].iter_mut().zip(self.w.iter().rev()) {
            *b = *w;
        }
        let back = |t: usize| -> &[f64; ROW] { self.back[n - t..].first_chunk().unwrap_or(&[0.0; ROW]) };
        let of = |t: usize| if self.doubtful[t] { low } else { 1.0 };
        for (e, w) in self.e[ORDER..]
            .iter_mut()
            .zip(&self.w[ORDER..])
            .zip(&self.doubtful[ORDER..])
            .map(|((e, w), d)| (e, if *d { low * w } else { *w }))
        {
            *e = w;
        }
        // the first row is summed; every further one is the one above it but for what changes where the weight does
        let first: [f64; K] = std::array::from_fn(|j| dot(&self.e[ORDER..], &self.w[ORDER - j..n - j]));
        let sum = |list: &mut dyn Iterator<Item = (f64, usize)>| {
            let mut m = [[0.0f64; ROW]; K];
            while let Some(first) = list.next() {
                let mut four = [first, (0.0, first.1), (0.0, first.1), (0.0, first.1)];
                four[1..].iter_mut().for_each(|x| *x = list.next().unwrap_or(*x));
                squares(&mut m, four.map(|x| x.0), four.map(|x| back(x.1)));
            }
            m
        };
        let mut v = 0.0;
        // (what is behind the end is nothing: w[n - 1 - i] is back[1 + i])
        let ends = sum(&mut (ORDER..=n).filter_map(|t| {
            let now = if t < n { of(t) } else { 0.0 };
            let d = now - std::mem::replace(&mut v, now);
            (d != 0.0).then_some((d, t))
        }));
        let pulses = sum(&mut (ORDER..n).filter(|t| self.pulse[*t]).map(|t| (of(t), t)));
        let mut all = [[0.0f64; K]; K];
        all[0] = first;
        for i in 1..K {
            for j in i..K {
                all[i][j] = all[i - 1][j - 1] + ends[i][j];
            }
        }
        let m = |i: usize, j: usize| all[i][j] - pulses[i][j];
        if m(0, 0) < 1e-9 {
            return None;
        }
        let floor = m(0, 0) * FLOOR;
        // (Cholesky, as the rows of the upper half stand)
        let mut l = [[0.0f64; ORDER]; ORDER];
        let mut y = [0.0f64; ORDER];
        for i in 0..ORDER {
            for j in 0..=i {
                let v = m(j + 1, i + 1) + if i == j { floor } else { 0.0 } - dot(&l[i][..j], &l[j][..j]);
                if i == j {
                    if v <= 1e-3 * floor {
                        return None;
                    }
                    l[i][i] = v.sqrt();
                } else {
                    l[i][j] = v / l[j][j];
                }
            }
            y[i] = (-m(0, i + 1) - dot(&l[i][..i], &y[..i])) / l[i][i];
        }
        for i in (0..ORDER).rev() {
            let v = (i + 1..ORDER).fold(y[i], |v, q| v - l[q][i] * y[q]);
            y[i] = v / l[i][i];
        }
        Some(std::array::from_fn(|i| if i == 0 { 1.0 } else { y[i - 1] }))
    }
    /// The errors of the predictor, and their deviation where nothing is missing (a robust one: the median).
    fn errors(&mut self, a: &[f64; K]) -> f64 {
        let back: [f64; K] = std::array::from_fn(|i| a[ORDER - i]);
        let (e, rest) = self.e[ORDER..].as_chunks_mut::<8>();
        for (b, e) in e.iter_mut().enumerate() {
            // (eight of them at a time)
            let w = &self.w[8 * b..8 * b + ORDER + 8];
            let mut v = [0.0f64; 8];
            for (j, a) in back.iter().enumerate() {
                let w = eight(w, j);
                for k in 0..8 {
                    v[k] = a.mul_add(w[k], v[k]);
                }
            }
            *e = v;
        }
        let n = self.n - rest.len();
        for (e, w) in rest.iter_mut().zip(self.w[n - ORDER..].windows(K)) {
            *e = dot(w, &back);
        }
        self.sort.clear();
        self.sort.extend((ORDER..self.n).filter(|t| !self.doubtful[*t]).map(|t| self.e[t].abs()));
        if self.sort.len() < 2 * K {
            self.sort.clear();
            self.sort.extend(self.e[ORDER..].iter().map(|e| e.abs()));
        }
        let h = self.sort.len() / 2;
        (*self.sort.select_nth_unstable_by(h, f64::total_cmp).1 / 0.6745).max(1e-9)
    }
    /// The samples with the least error, none of them within the limit: how far they went, against how far they are beyond it. None: there is nothing to go by.
    fn interpolate(&mut self, a: &[f64; K], x: &[f32]) -> Option<f64> {
        let (n, m) = (self.n, self.at.len());
        // the way from where they are: normal equations, by columns, that far from the diagonal that the predictor reaches
        let mut back = [0.0f64; COL + K];
        for (b, a) in back[..K].iter_mut().rev().zip(a) {
            *b = *a;
        }
        for k in 0..m {
            let i = self.at[k];
            let reach = K.min(n - i);
            // places behind this one that it meets in an equation
            let wide = self.at[k + 1..].iter().take_while(|j| **j - i <= ORDER).count();
            let far = self.at[k + wide] - i;
            let mut wa = [0.0f64; K];
            for (x, (w, a)) in wa.iter_mut().zip(self.weight[i..i + reach].iter().zip(a)) {
                *x = w * a;
            }
            let g = -dot(&wa[..reach], &self.e[i..i + reach]);
            // eight places behind it at a time: to each goes a[j], a[j - 1], ..
            let mut h = [0.0f64; COL];
            for (s, h) in h.as_chunks_mut::<8>().0.iter_mut().enumerate().take(far / 8 + 1) {
                let mut v = [0.0f64; 8];
                for j in 8 * s..reach {
                    let o = ORDER + 8 * s - j;
                    let b = eight(&back, o);
                    for k in 0..8 {
                        v[k] = wa[j].mul_add(b[k], v[k]);
                    }
                }
                *h = v;
            }
            let c = &mut self.normal[k];
            c.fill(0.0);
            for (c, j) in c.iter_mut().zip(&self.at[k..=k + wide]) {
                *c = h[*j - i];
            }
            c[0] *= 1.0 + 1e-9;
            (self.down[k], self.wide[k]) = (g, wide);
        }
        for round in 0..ROUNDS {
            for k in 0..m {
                // (what it reaches, and the rest of the last step of eight)
                let n = (self.wide[k] + 8).next_multiple_of(8);
                self.band[k][..n].copy_from_slice(&self.normal[k][..n]);
                self.step[k] = self.down[k];
                if self.held[k] {
                    // (as good as fixed)
                    let (p, i) = (1e3 * self.band[k][0], self.at[k]);
                    self.band[k][0] += p;
                    self.step[k] += p * (x[i] as f64 - self.w[i]);
                }
            }
            for k in 0..m {
                let (c, rest) = self.band[k..].split_at_mut(1);
                let (c, wide) = (&mut c[0], self.wide[k]);
                if c[0] <= 1e-18 || !c[0].is_finite() {
                    return None;
                }
                let d = 1.0 / c[0].sqrt();
                c[..=wide].iter_mut().for_each(|v| *v *= d);
                c[0] = d;
                let s = self.step[k] * d;
                self.step[k] = s;
                for q in 1..=wide {
                    add(&mut rest[q - 1], -c[q], &c[q..], wide - q + 1);
                    self.step[k + q] -= c[q] * s;
                }
            }
            for k in (0..m).rev() {
                let (c, wide) = (&self.band[k], self.wide[k]);
                self.step[k] = (self.step[k] - dot(&c[1..=wide], &self.step[k + 1..=k + wide])) * c[0];
            }
            // (it went at least as far as the limit, to the same side)
            let mut other = false;
            for (k, i) in self.at.iter().enumerate() {
                let (was, side) = (x[*i].abs() as f64, x[*i].signum() as f64);
                let held = (self.w[*i] + self.step[k]) * side < if self.held[k] { was } else { 0.999 * was };
                other |= held != self.held[k];
                self.held[k] = held;
            }
            if !other || round + 1 == ROUNDS {
                break;
            }
        }
        let (mut way, mut all) = (0.0, 1e-30);
        for (k, i) in self.at.iter().enumerate() {
            let (was, side) = (x[*i].abs() as f64, x[*i].signum() as f64);
            let v = ((self.w[*i] + self.step[k]) * side).clamp(was, 8.0 * was);
            way += (v - self.w[*i] * side).powi(2);
            all += (v - was).powi(2);
            self.w[*i] = side * v;
        }
        Some(way / all)
    }
}
