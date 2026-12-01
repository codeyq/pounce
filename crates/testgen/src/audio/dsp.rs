//! Offline DSP building blocks, 48 kHz.
use crate::math::Rng;
pub const SR: f32 = 48000.0;
pub const TAU: f32 = std::f32::consts::TAU;
pub fn db(x: f32) -> f32 { 10f32.powf(x / 20.0) }
pub fn midi(n: f32) -> f32 { 440.0 * 2f32.powf((n - 69.0) / 12.0) }
/// Stereo buffer.
#[derive(Clone, Default)]
pub struct Buf { pub l: Vec<f32>, pub r: Vec<f32> }
impl Buf {
    pub fn new(n: usize) -> Buf { Buf { l: vec![0.0; n], r: vec![0.0; n] } }
    pub fn secs(s: f64) -> Buf { Buf::new((s * SR as f64).round() as usize) }
    pub fn len(&self) -> usize { self.l.len() }
    pub fn is_empty(&self) -> bool { self.l.is_empty() }
    pub fn add(&mut self, i: usize, l: f32, r: f32) { if i < self.l.len() { self.l[i] += l; self.r[i] += r } }
    pub fn pan(&mut self, i: usize, v: f32, pan: f32) { let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4; self.add(i, v * a.cos() * 1.2, v * a.sin() * 1.2) }
    pub fn mix(&mut self, o: &Buf, g: f32) { for (a, b) in self.l.iter_mut().zip(&o.l) { *a += b * g } for (a, b) in self.r.iter_mut().zip(&o.r) { *a += b * g } }
    pub fn gain(&mut self, g: f32) { for v in self.l.iter_mut().chain(self.r.iter_mut()) { *v *= g } }
    pub fn map(&mut self, mut f: impl FnMut(usize, f32, f32) -> (f32, f32)) { for i in 0..self.l.len() { let (a, b) = f(i, self.l[i], self.r[i]); self.l[i] = a; self.r[i] = b } }
    pub fn peak(&self) -> f32 { self.l.iter().chain(&self.r).fold(0.0, |m, v| m.max(v.abs())) }
    pub fn fade(&mut self, a: f32, b: f32) { let n = self.len() as f32; self.map(|i, l, r| { let t = i as f32; let g = (t / (a * SR)).min(1.0).min(((n - t) / (b * SR)).clamp(0.0, 1.0)); let g = g * g * (3.0 - 2.0 * g); (l * g, r * g) }) }
    pub fn interleaved(&self) -> Vec<f32> { self.l.iter().zip(&self.r).flat_map(|(a, b)| [*a, *b]).collect() }
}
/// Topology-preserving state-variable filter.
#[derive(Clone, Copy, Default)]
pub struct Svf { a: f32, b: f32 }
impl Svf {
    /// (low, band, high) outputs
    pub fn run(&mut self, x: f32, fc: f32, q: f32) -> (f32, f32, f32) {
        let g = (std::f32::consts::PI * fc.clamp(10.0, 20000.0) / SR).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let v1 = a1 * (self.a + g * v3);
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        (v2, v1, x - k * v1 - v2)
    }
    pub fn lp(&mut self, x: f32, fc: f32, q: f32) -> f32 { self.run(x, fc, q).0 }
    pub fn bp(&mut self, x: f32, fc: f32, q: f32) -> f32 { self.run(x, fc, q).1 / q }
    pub fn hp(&mut self, x: f32, fc: f32, q: f32) -> f32 { self.run(x, fc, q).2 }
}
#[derive(Clone, Copy, Default)]
pub struct OnePole(f32);
impl OnePole { pub fn lp(&mut self, x: f32, fc: f32) -> f32 { let k = 1.0 - (-TAU * fc / SR).exp(); self.0 += (x - self.0) * k; self.0 } }
/// Pink noise (Kellet).
#[derive(Clone, Default)]
pub struct Pink([f32; 7]);
impl Pink {
    pub fn next(&mut self, r: &mut Rng) -> f32 {
        let w = r.f() * 2.0 - 1.0;
        let b = &mut self.0;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.1538520;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        let o = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
        b[6] = w * 0.115926;
        o * 0.11
    }
}
/// Band-limited sawtooth.
pub fn saw(phase: f32, dt: f32) -> f32 {
    let t = phase;
    let blep = if t < dt { let x = t / dt; x + x - x * x - 1.0 } else if t > 1.0 - dt { let x = (t - 1.0) / dt; x * x + x + x + 1.0 } else { 0.0 };
    2.0 * t - 1.0 - blep
}
/// Attack/decay/sustain/release level at t for a note held `hold` seconds.
pub fn adsr(t: f32, hold: f32, a: f32, d: f32, s: f32, r: f32) -> f32 {
    if t < 0.0 { return 0.0 }
    let on = |t: f32| if t < a { t / a } else { s + (1.0 - s) * (-(t - a) / d).exp() };
    if t < hold { on(t) } else { on(hold) * (-(t - hold) / r).exp() }
}
/// 8-line feedback delay network reverb with modulated lines and damping.
pub fn reverb(x: &Buf, secs: f32, damp_hz: f32, predelay: f32, size: f32, seed: u64) -> Buf {
    let n = x.len();
    let mut rng = Rng::new(seed);
    let base = [1433.0f32, 1601.0, 1867.0, 2053.0, 2251.0, 2399.0, 2617.0, 2797.0];
    let len: Vec<usize> = base.iter().map(|b| (b * size) as usize + rng.below(37) as usize).collect();
    let g: Vec<f32> = len.iter().map(|l| 10f32.powf(-3.0 * *l as f32 / SR / secs)).collect();
    let mut d: Vec<Vec<f32>> = len.iter().map(|l| vec![0.0; l + 64]).collect();
    let mut lp = [OnePole::default(); 8];
    let mut hp = [OnePole::default(); 8];
    let pd = (predelay * SR) as usize;
    // input diffusion
    let mut ap: Vec<(Vec<f32>, usize, f32)> = [142usize, 107, 379, 277, 151, 113, 367, 263].iter().map(|l| (vec![0.0; (*l as f32 * size) as usize + 1], 0, 0.62)).collect();
    let mut o = Buf::new(n);
    for i in 0..n {
        let w = i;
        let (mut a, mut b) = if i >= pd { (x.l[i - pd], x.r[i - pd]) } else { (0.0, 0.0) };
        for (k, (buf, p, g)) in ap.iter_mut().enumerate() { let v = if k < 4 { &mut a } else { &mut b }; let z = buf[*p]; let y = *v - z * *g; buf[*p] = y; *v = z + y * *g; *p = (*p + 1) % buf.len() }
        let mut y = [0f32; 8];
        for k in 0..8 {
            let m = 8.0 + 7.0 * (TAU * (0.31 + 0.07 * k as f32) * i as f32 / SR + k as f32).sin();
            let l = d[k].len();
            let pos = (w % l + l) as f32 - len[k] as f32 + m - 8.0;
            let p0 = pos.floor();
            let f = pos - p0;
            let (i0, i1) = ((p0 as usize) % l, (p0 as usize + 1) % l);
            let s = d[k][i0] * (1.0 - f) + d[k][i1] * f;
            let s = lp[k].lp(s, damp_hz);
            y[k] = s - hp[k].lp(s, 90.0);
        }
        // Hadamard-like mixing (fast Walsh transform)
        let mut v = y;
        for s in [1usize, 2, 4] { let mut j = 0; while j < 8 { for q in j..j + s { let (p, r) = (v[q], v[q + s]); v[q] = p + r; v[q + s] = p - r } j += 2 * s } }
        for k in 0..8 { let l = d[k].len(); d[k][w % l] = v[k] * 0.353_553 * g[k] + if k % 2 == 0 { a } else { b } * 0.5 }
        o.l[i] = (y[0] + y[2] - y[4] + y[6]) * 0.5;
        o.r[i] = (y[1] + y[3] - y[5] + y[7]) * 0.5;
    }
    o
}
/// Ping-pong delay (wet only).
pub fn ping_pong(x: &Buf, time: f32, fb: f32, hp_hz: f32, lp_hz: f32) -> Buf {
    let n = x.len();
    let d = ((time * SR) as usize).max(1);
    let mut o = Buf::new(n);
    let (mut a, mut b, mut c, mut e) = (OnePole::default(), OnePole::default(), OnePole::default(), OnePole::default());
    for i in 0..n {
        let (pl, pr) = if i >= d { (o.l[i - d], o.r[i - d]) } else { (0.0, 0.0) };
        let (xl, xr) = if i >= d { (x.l[i - d], x.r[i - d]) } else { (0.0, 0.0) };
        let mut nl = 0.5 * (xl + xr) + pr * fb;
        let mut nr = pl * fb;
        nl = a.lp(nl, lp_hz);
        nl -= c.lp(nl, hp_hz);
        nr = b.lp(nr, lp_hz);
        nr -= e.lp(nr, hp_hz);
        (o.l[i], o.r[i]) = (nl, nr);
    }
    o
}

// ---------------------------------------------------------------- loudness (ITU-R BS.1770-4)
#[derive(Clone, Copy)]
struct Biquad { b: [f64; 3], a: [f64; 2], z: [f64; 2] }
impl Biquad { fn run(&mut self, x: f64) -> f64 { let y = self.b[0] * x + self.z[0]; self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1]; self.z[1] = self.b[2] * x - self.a[1] * y; y } }
fn k_filters() -> [Biquad; 2] {
    [Biquad { b: [1.53512485958697, -2.69169618940638, 1.19839281085285], a: [-1.69065929318241, 0.73248077421585], z: [0.0; 2] }, Biquad { b: [1.0, -2.0, 1.0], a: [-1.99004745483398, 0.99007225036621], z: [0.0; 2] }]
}
/// Integrated loudness in LUFS.
pub fn lufs(x: &Buf) -> f64 {
    let mut f = [k_filters(), k_filters()];
    let n = x.len();
    let mut cum = vec![0f64; n + 1];
    for i in 0..n {
        let mut e = 0.0;
        for (c, s) in [(0usize, x.l[i]), (1, x.r[i])] { let mut v = s as f64; for b in &mut f[c] { v = b.run(v) } e += v * v }
        cum[i + 1] = cum[i] + e;
    }
    let (block, hop) = (19200usize, 4800usize);
    let mut p = vec![];
    let mut i = 0;
    while i + block <= n { p.push((cum[i + block] - cum[i]) / block as f64); i += hop }
    let l = |e: f64| -0.691 + 10.0 * e.max(1e-12).log10();
    let g1: Vec<f64> = p.iter().copied().filter(|e| l(*e) > -70.0).collect();
    if g1.is_empty() { return -99.0 }
    let rel = l(g1.iter().sum::<f64>() / g1.len() as f64) - 10.0;
    let g2: Vec<f64> = g1.iter().copied().filter(|e| l(*e) > rel).collect();
    l(g2.iter().sum::<f64>() / g2.len().max(1) as f64)
}
fn os_kernel() -> Vec<[f32; 16]> {
    // 4x polyphase windowed sinc, 16 taps per phase
    (0..4).map(|p| std::array::from_fn(|k| { let t = k as f32 - 7.0 - p as f32 / 4.0; let s = if t.abs() < 1e-6 { 1.0 } else { (std::f32::consts::PI * t).sin() / (std::f32::consts::PI * t) }; let w = 0.5 + 0.5 * (std::f32::consts::PI * t / 8.5).cos(); s * w.max(0.0) })).collect()
}
/// True peak in dBTP (4x oversampled).
pub fn true_peak_db(x: &Buf) -> f32 {
    let k = os_kernel();
    let mut m = 0f32;
    for c in [&x.l, &x.r] { for i in 0..c.len() { for p in &k { let mut s = 0.0; for (j, h) in p.iter().enumerate() { let q = i as i64 + j as i64 - 7; if q >= 0 && (q as usize) < c.len() { s += c[q as usize] * h } } m = m.max(s.abs()) } } }
    20.0 * m.max(1e-9).log10()
}
/// Look-ahead true-peak limiter.
pub fn limit(x: &mut Buf, ceiling_db: f32) {
    let k = os_kernel();
    let n = x.len();
    let c = db(ceiling_db);
    let mut g = vec![1f32; n];
    for ch in [&x.l, &x.r] { for i in 0..n { let mut m = 0f32; for p in &k { let mut s = 0.0; for (j, h) in p.iter().enumerate() { let q = i as i64 + j as i64 - 7; if q >= 0 && (q as usize) < n { s += ch[q as usize] * h } } m = m.max(s.abs()) } if m > c { g[i] = g[i].min(c / m) } } }
    // minimum over the look-ahead window, then smooth: instant hold, 5 ms attack, 120 ms release
    let la = 240usize;
    let mut mn = vec![1f32; n];
    let mut dq: std::collections::VecDeque<usize> = Default::default();
    for i in (0..n).rev() { while dq.back().is_some_and(|b| g[*b] >= g[i]) { dq.pop_back(); } dq.push_back(i); while dq.front().is_some_and(|f| *f > i + la) { dq.pop_front(); } mn[i] = g[*dq.front().unwrap()] }
    let mut e = 1f32;
    let mut env = vec![1f32; n];
    let rel = 1.0 - (-1.0 / (0.12 * SR)).exp();
    for i in 0..n { e = if mn[i] < e { mn[i] } else { e + (mn[i] - e) * rel }; env[i] = e }
    // box smoothing of the attack
    let mut acc = 0f64;
    for i in 0..n + la {
        acc += env[i.min(n - 1)] as f64;
        if i >= la { acc -= env[i - la] as f64; let s = (acc / la as f64) as f32; let j = i - la; let s = s.min(1.0); x.l[j] *= s.min(env[j].max(s)); x.r[j] *= s.min(env[j].max(s)) }
    }
}
/// Normalise to a loudness with a true-peak ceiling (iterates because limiting lowers loudness).
pub fn master(x: &mut Buf, target: f64, ceiling: f32) -> (f64, f32) {
    let src = x.clone();
    let mut gain = target - lufs(&src);
    for _ in 0..4 {
        *x = src.clone();
        x.gain(db(gain as f32));
        limit(x, ceiling - 0.15);
        let l = lufs(x);
        if (l - target).abs() < 0.08 { break }
        gain += target - l;
    }
    // absolute safety
    let tp = true_peak_db(x);
    if tp > ceiling { x.gain(db(ceiling - tp)) }
    (lufs(x), true_peak_db(x))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loudness_reference() {
        // 997 Hz sine at -23 dBFS in both channels reads -23 LUFS + 3 dB
        let mut b = Buf::secs(1.5);
        let a = db(-23.0);
        b.map(|i, _, _| { let s = (TAU * 997.0 * i as f32 / SR).sin() * a; (s, s) });
        assert!((lufs(&b) + 23.0).abs() < 0.1, "{}", lufs(&b));
        assert!((true_peak_db(&b) + 23.0).abs() < 0.1, "{}", true_peak_db(&b));
    }
    #[test]
    fn mastering_hits_target() {
        let mut b = Buf::secs(2.5);
        let mut r = Rng::new(3);
        b.map(|i, _, _| { let e = if i % 24000 < 2400 { 1.0 } else { 0.15 }; ((r.f() - 0.5) * e, (r.f() - 0.5) * e) });
        let (l, tp) = master(&mut b, -14.0, -1.0);
        assert!((l + 14.0).abs() < 0.3 && tp <= -0.99, "{l} {tp}");
    }
}
