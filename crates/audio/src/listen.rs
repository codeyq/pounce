//! What only the listener hears: mono and side listening, dim, the input while recording. It is applied in the device callback, behind the
//! meters; renders never contain it.
use crate::ring::{Cell3, Ring};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListenMode {
    #[default]
    Stereo,
    /// (L + R) / 2 on both sides.
    Mono,
    Left,
    Right,
    /// (L − R) / 2 on both sides: what mono loses.
    Side,
    /// Sides exchanged.
    Swap,
}
pub const LISTEN_MODES: [ListenMode; 6] = [ListenMode::Stereo, ListenMode::Mono, ListenMode::Left, ListenMode::Right, ListenMode::Side, ListenMode::Swap];
impl ListenMode {
    pub fn id(self) -> &'static str {
        match self {
            ListenMode::Stereo => "stereo",
            ListenMode::Mono => "mono",
            ListenMode::Left => "left",
            ListenMode::Right => "right",
            ListenMode::Side => "side",
            ListenMode::Swap => "swap",
        }
    }
    pub fn parse(s: &str) -> Option<ListenMode> {
        LISTEN_MODES.into_iter().find(|m| m.id() == s)
    }
    fn matrix(self) -> [f32; 4] {
        match self {
            ListenMode::Stereo => [1.0, 0.0, 0.0, 1.0],
            ListenMode::Mono => [0.5, 0.5, 0.5, 0.5],
            ListenMode::Left => [1.0, 0.0, 1.0, 0.0],
            ListenMode::Right => [0.0, 1.0, 0.0, 1.0],
            ListenMode::Side => [0.5, -0.5, 0.5, -0.5],
            ListenMode::Swap => [0.0, 1.0, 1.0, 0.0],
        }
    }
}
/// Settings, shared between the interface and the device callback.
pub struct Listen {
    mode: AtomicU32,
    dim: AtomicU32,
    /// Input monitoring: gain (0 = off), and why it was switched off.
    gain: AtomicU32,
    howl: AtomicBool,
    input: Ring,
    input_rate: AtomicU64,
    /// Beeps of a count-in: (host ns of the first beep, ns between, number).
    beeps: Cell3,
}
impl Default for Listen {
    fn default() -> Self {
        Listen {
            mode: AtomicU32::new(0),
            dim: AtomicU32::new(1f32.to_bits()),
            gain: AtomicU32::new(0f32.to_bits()),
            howl: AtomicBool::new(false),
            input: Ring::new(1 << 14),
            input_rate: AtomicU64::new(48000f64.to_bits()),
            beeps: Cell3::new([0; 3]),
        }
    }
}
/// Level (linear) from which on the input counts as feedback when it stays there.
const HOWL: f32 = 0.7;
/// Frames of input that are kept between the two devices, as a multiple of what is asked for at once.
const AHEAD: u64 = 2;
impl Listen {
    pub fn mode(&self) -> ListenMode {
        LISTEN_MODES.get(self.mode.load(Relaxed) as usize).copied().unwrap_or_default()
    }
    pub fn set_mode(&self, m: ListenMode) {
        self.mode.store(m as u32, Relaxed)
    }
    /// Linear gain of the dimmed output (1 = not dimmed).
    pub fn dim(&self) -> f32 {
        f32::from_bits(self.dim.load(Relaxed))
    }
    pub fn set_dim(&self, v: f32) {
        self.dim.store(v.clamp(0.0, 1.0).to_bits(), Relaxed)
    }
    /// Gain of the input in the output; 0 = not monitored.
    pub fn set_input(&self, gain: f32) {
        if gain > 0.0 {
            self.howl.store(false, Relaxed);
        }
        self.gain.store(gain.clamp(0.0, 2.0).to_bits(), Relaxed)
    }
    pub fn input(&self) -> f32 {
        f32::from_bits(self.gain.load(Relaxed))
    }
    /// The input was taken out of the output because it fed back.
    pub fn howled(&self) -> bool {
        self.howl.load(Relaxed)
    }
    pub fn set_input_rate(&self, rate: f64) {
        self.input_rate.store(rate.to_bits(), Relaxed)
    }
    /// From the capture callback: interleaved frames.
    pub fn push_input(&self, x: &[f32], channels: usize) {
        if self.input() <= 0.0 {
            return;
        }
        let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
        for c in x.chunks(256 * channels.max(1)) {
            let n = c.len() / channels.max(1);
            if self.input.written() - self.input.consumed() + n as u64 > self.input.capacity() {
                return;
            }
            for (i, f) in c.chunks_exact(channels.max(1)).enumerate() {
                (l[i], r[i]) = (f[0], f[(channels > 1) as usize]);
            }
            self.input.push(&l[..n], &r[..n]);
        }
    }
    /// A beep at `first` (host ns) and every `step` after it, `count` of them; the last one is higher.
    pub fn count_in(&self, first: u64, step: u64, count: u32) {
        self.beeps.set([first, step, count as u64])
    }
    /// Host times (ns) of the beeps that were asked for.
    pub fn beeps(&self) -> Vec<u64> {
        let [first, step, count] = self.beeps.get();
        (0..count).map(|k| first + k * step).collect()
    }
    pub fn no_beeps(&self) {
        self.beeps.set([0; 3])
    }
}
/// The callback's side: smooth changes, no locks, no allocation.
pub(crate) struct Ear {
    rate: f64,
    m: [f32; 4],
    dim: f32,
    gain: f32,
    /// Place in the input, frames.
    at: f64,
    running: bool,
    loud: f32,
    /// Samples the input has been loud.
    hot: u32,
}
impl Ear {
    pub fn new(rate: u32) -> Ear {
        Ear { rate: rate as f64, m: ListenMode::Stereo.matrix(), dim: 1.0, gain: 0.0, at: 0.0, running: false, loud: 0.0, hot: 0 }
    }
    /// `host`: time at which the first frame is heard.
    pub fn process(&mut self, l: &Listen, out: &mut [f32], host: u64) {
        let n = out.len() / 2;
        if n == 0 {
            return;
        }
        let (to, dim) = (l.mode().matrix(), l.dim());
        if to != self.m || dim != self.dim || to != ListenMode::Stereo.matrix() || dim != 1.0 {
            let k = 1.0 / n as f32;
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let t = (i + 1) as f32 * k;
                let m: [f32; 4] = std::array::from_fn(|j| self.m[j] + (to[j] - self.m[j]) * t);
                let d = self.dim + (dim - self.dim) * t;
                (f[0], f[1]) = ((m[0] * f[0] + m[1] * f[1]) * d, (m[2] * f[0] + m[3] * f[1]) * d);
            }
            (self.m, self.dim) = (to, dim);
        }
        self.input(l, out, n);
        let [first, step, count] = l.beeps.get();
        if count > 0 && step > 0 {
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let t = host + (i as f64 * 1e9 / self.rate) as u64;
                if t < first {
                    continue;
                }
                let (k, into) = ((t - first) / step, ((t - first) % step) as f64 * 1e-9);
                if k < count && into < 0.06 {
                    let hz = if k + 1 == count { 1760.0 } else { 880.0 };
                    let env = (into / 0.002).min(1.0) * ((0.06 - into) / 0.03).clamp(0.0, 1.0);
                    let v = ((2.0 * std::f64::consts::PI * hz * into).sin() * env * 0.25) as f32;
                    f[0] += v;
                    f[1] += v;
                }
            }
        }
    }
    fn input(&mut self, l: &Listen, out: &mut [f32], n: usize) {
        let want = l.input();
        if want <= 0.0 && self.gain <= 0.0 {
            self.running = false;
            l.input.set_consumed(l.input.written());
            return;
        }
        let ratio = f64::from_bits(l.input_rate.load(Relaxed)) / self.rate;
        let need = (n as f64 * ratio).ceil() as u64 + 2;
        let have = l.input.written();
        if !self.running {
            if have < l.input.consumed() + AHEAD * need {
                return;
            }
            self.running = true;
            self.at = (have - AHEAD * need) as f64;
        }
        // the two devices have clocks of their own: far behind or ahead it starts again in the middle
        let left = have as f64 - self.at;
        if left < need as f64 || left > (3 * AHEAD * need) as f64 {
            self.running = false;
            self.gain = 0.0;
            l.input.set_consumed(have.saturating_sub(AHEAD * need));
            return;
        }
        let step = (want - self.gain) / n as f32;
        for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let p = self.at + i as f64 * ratio;
            let (k, t) = (p as u64, (p.fract()) as f32);
            let (a, b) = (l.input.get(k), l.input.get(k + 1));
            let g = self.gain + step * i as f32;
            for c in 0..2 {
                let v = a[c] + (b[c] - a[c]) * t;
                self.loud = v.abs().max(self.loud * 0.9995);
                f[c] = (f[c] + v * g).clamp(-1.0, 1.0);
            }
            self.hot = if self.loud > HOWL { self.hot + 1 } else { 0 };
        }
        self.gain = want;
        self.at += n as f64 * ratio;
        l.input.set_consumed(self.at as u64);
        // a fifth of a second close to full scale without a pause is a loop, not a voice
        if self.hot as f64 > self.rate * 0.2 {
            l.howl.store(true, Relaxed);
            l.gain.store(0f32.to_bits(), Relaxed);
            self.hot = 0;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(ear: &mut Ear, l: &Listen, x: [f32; 2], host: u64) -> Vec<f32> {
        let mut out: Vec<f32> = (0..512).flat_map(|_| x).collect();
        ear.process(l, &mut out, host);
        out
    }
    #[test]
    fn modes_are_exact_and_changes_are_smooth() {
        let (l, mut e) = (Listen::default(), Ear::new(48000));
        assert_eq!(run(&mut e, &l, [0.5, 0.25], 0), [0.5f32, 0.25].repeat(512));
        for (m, want) in [(ListenMode::Mono, [0.375, 0.375]), (ListenMode::Side, [0.125, 0.125]), (ListenMode::Left, [0.5, 0.5]), (ListenMode::Right, [0.25, 0.25]), (ListenMode::Swap, [0.25, 0.5])] {
            l.set_mode(m);
            let a = run(&mut e, &l, [0.5, 0.25], 0);
            let step = a.as_chunks::<2>().0.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(step < 0.002, "{m:?} {step}");
            assert_eq!(run(&mut e, &l, [0.5, 0.25], 0), want.repeat(512), "{m:?}");
        }
        l.set_mode(ListenMode::Stereo);
        l.set_dim(0.1);
        run(&mut e, &l, [0.5, 0.25], 0);
        assert!((run(&mut e, &l, [0.5, 0.25], 0)[0] - 0.05).abs() < 1e-6);
    }
    #[test]
    fn input_is_heard_late_by_little_and_feedback_is_cut() {
        let (l, mut e) = (Listen::default(), Ear::new(48000));
        // off: nothing arrives
        l.push_input(&[0.1; 256], 1);
        assert!(run(&mut e, &l, [0.0; 2], 0).iter().all(|v| *v == 0.0));
        l.set_input(1.0);
        let mut n = 0u64;
        let mut late = None;
        for k in 0..40 {
            let x: Vec<f32> = (0..512).map(|i| if (n + i) == 4096 { 0.5 } else { 0.0 }).collect();
            l.push_input(&x, 1);
            n += 512;
            let y = run(&mut e, &l, [0.0; 2], 0);
            if let Some(i) = y.as_chunks::<2>().0.iter().position(|f| f[0] > 0.2) {
                late = Some(k * 512 + i as u64 - 4096);
            }
        }
        // the block itself and one more, 21 ms
        assert!(late.is_some_and(|v| v <= 1100), "{late:?}");
        assert!(!l.howled());
        for _ in 0..40 {
            l.push_input(&[0.95; 512], 1);
            run(&mut e, &l, [0.0; 2], 0);
        }
        assert!(l.howled() && l.input() == 0.0);
        l.push_input(&[0.95; 512], 1);
        run(&mut e, &l, [0.0; 2], 0);
        assert!(run(&mut e, &l, [0.0; 2], 0).iter().all(|v| *v == 0.0));
    }
    #[test]
    fn the_count_in_beeps_on_time() {
        let (l, mut e) = (Listen::default(), Ear::new(48000));
        l.count_in(1_000_000_000, 500_000_000, 3);
        let mut on = vec![];
        for k in 0..300u64 {
            let host = k * 512 * 1_000_000_000 / 48000;
            for (i, f) in run(&mut e, &l, [0.0; 2], host).as_chunks::<2>().0.iter().enumerate() {
                if f[0].abs() > 0.02 {
                    on.push(host as f64 * 1e-9 + i as f64 / 48000.0);
                }
            }
        }
        let starts: Vec<f64> = on.iter().copied().scan(-1.0, |p, t| { let s = t - *p > 0.1; *p = t; Some((s, t)) }).filter(|x| x.0).map(|x| x.1).collect();
        assert_eq!(starts.len(), 3);
        for (s, want) in starts.iter().zip([1.0, 1.5, 2.0]) {
            assert!((s - want).abs() < 0.001, "{s}");
        }
        assert!(on.last().unwrap() < &2.07);
    }
}
