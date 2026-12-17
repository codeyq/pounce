//! WSOLA time stretch on a running stereo stream: cheap, low latency, pitch exact. Used for pitch-corrected shuttle playback.
//! What is heard goes with pictures: a grain plays 20 ms of the input at its own speed, so that a moment of it comes up to 10 ms before or after its time (more when it is played slowly), and
//! the search for what continues the sound moves it as far again. Where something begins (a beep, a beat, a word after a pause) that would be heard: there a grain is laid so that it is heard at
//! its time, what was before ends there, and what comes after does not begin it again.
use super::block::dot;
use super::math::hann;
use std::collections::VecDeque;

/// Samples skipped between coarse search lags.
const DEC: usize = 4;
/// Groups of them in a cell (1 ms at 48 kHz), in which something begins where it is ten times as strong as those before it (so many that the pulses of a low voice, 60 in a second, are none).
const CELL: usize = 12;
const BEFORE: usize = 17;
const STRONGER: f32 = 10.0;
/// What is weaker than this (a sine at -55 dB) begins nothing.
const FLOOR: f32 = 2e-5;
/// Cells from one beginning to the next.
const APART: i64 = 40;
/// Samples in which what was before ends where something begins, and of a beginning that are not heard again.
const ENDS: usize = 96;
pub struct Wsola {
    /// Output hop = overlap length.
    h: usize,
    /// Search radius.
    r: usize,
    fade: Vec<f32>,
    /// Input history, planar; index 0 is input frame `base`.
    l: Vec<f32>,
    rr: Vec<f32>,
    /// Decimated mono copy of the same history.
    m: Vec<f32>,
    len: usize,
    base: i64,
    /// Start of the last grain and nominal position of the next one.
    s: i64,
    nominal: f64,
    /// Finished output not yet handed out.
    ol: Vec<f32>,
    or: Vec<f32>,
    have: usize,
    at: usize,
    cold: bool,
    /// Input frames at which something begins that has not been heard yet, and the last one that was.
    starts: VecDeque<i64>,
    heard: i64,
    /// Cells that were looked at, the strength of the last ones, and the one of the last beginning.
    cells: i64,
    strong: VecDeque<f32>,
    began: i64,
}
impl Wsola {
    pub fn new(rate: f64) -> Wsola {
        let h = ((rate * 0.010) as usize).next_multiple_of(16);
        let r = ((rate * 0.012) as usize).next_multiple_of(DEC);
        let cap = 16 * (h + r) + 8192;
        Wsola {
            h,
            r,
            fade: (0..h).map(|i| hann(i, 2 * h) as f32).collect(),
            l: vec![0.0; cap],
            rr: vec![0.0; cap],
            m: vec![0.0; cap / DEC],
            len: 0,
            base: 0,
            s: 0,
            nominal: 0.0,
            ol: vec![0.0; h],
            or: vec![0.0; h],
            have: 0,
            at: 0,
            cold: true,
            starts: VecDeque::with_capacity(64),
            heard: i64::MIN / 2,
            cells: 0,
            strong: VecDeque::with_capacity(BEFORE + 1),
            began: i64::MIN / 2,
        }
    }
    pub fn reset(&mut self) {
        self.len = 0;
        self.base = 0;
        self.s = 0;
        self.nominal = 0.0;
        self.have = 0;
        self.at = 0;
        self.cold = true;
        self.starts.clear();
        self.strong.clear();
        (self.heard, self.cells, self.began) = (i64::MIN / 2, 0, i64::MIN / 2);
    }
    /// Largest speed supported without skipping input.
    pub fn max_speed() -> f64 {
        16.0
    }
    /// From the next frame of the output on the speed is `new` instead of `old`. A grain that is under way goes on as it is; the next one is where the
    /// input is then.
    pub fn retime(&mut self, old: f64, new: f64) {
        if !self.cold {
            let of = |v: f64| v.clamp(0.1, Self::max_speed());
            self.nominal += self.at as f64 * (of(old) - of(new))
        }
    }
    /// Fills planar output at `speed` input frames per output frame; `pull` supplies the next input frames.
    pub fn process(&mut self, speed: f64, l: &mut [f32], r: &mut [f32], pull: &mut dyn FnMut(&mut [f32], &mut [f32])) {
        let mut o = 0;
        while o < l.len() {
            if self.at == self.have {
                self.grain(speed.clamp(0.1, Self::max_speed()), pull);
            }
            let k = (self.have - self.at).min(l.len() - o);
            l[o..o + k].copy_from_slice(&self.ol[self.at..self.at + k]);
            r[o..o + k].copy_from_slice(&self.or[self.at..self.at + k]);
            self.at += k;
            o += k;
        }
    }
    fn ensure(&mut self, lo: i64, hi: i64, pull: &mut dyn FnMut(&mut [f32], &mut [f32])) {
        let keep = (lo - self.base).max(0) as usize / DEC * DEC;
        if hi - self.base > self.l.len() as i64 && keep > 0 {
            let keep = keep.min(self.len);
            self.l.copy_within(keep..self.len, 0);
            self.rr.copy_within(keep..self.len, 0);
            self.m.copy_within(keep / DEC..self.len.div_ceil(DEC), 0);
            self.len -= keep;
            self.base += keep as i64;
        }
        let need = (hi - self.base).max(0) as usize;
        if need > self.len {
            let a = self.len;
            // whole decimation groups
            let b = need.next_multiple_of(DEC).min(self.l.len());
            pull(&mut self.l[a..b], &mut self.rr[a..b]);
            for g in a / DEC..b / DEC {
                let mut s = 0.0;
                for k in 0..DEC {
                    // unequal weights: anti-phase material must not vanish
                    s += self.l[g * DEC + k] + 0.61 * self.rr[g * DEC + k];
                }
                self.m[g] = s;
            }
            self.len = b;
            self.listen()
        }
    }
    /// Where something begins in what came in.
    fn listen(&mut self) {
        let first = self.base / DEC as i64;
        // (of what a high speed passes over nothing is kept)
        self.cells = self.cells.max((first + CELL as i64 - 1) / CELL as i64);
        while ((self.cells + 1) * CELL as i64 - first) as usize <= self.len / DEC {
            let a = (self.cells * CELL as i64 - first) as usize;
            let c = &self.m[a..a + CELL];
            let e = dot(c, c) / CELL as f32;
            let before = self.strong.iter().sum::<f32>() / BEFORE as f32;
            if self.strong.len() == BEFORE && e > FLOOR && e > STRONGER * before && self.cells - self.began >= APART {
                // (it may have begun in the cell before)
                let peak = c.iter().fold(0f32, |p, x| p.max(x.abs()));
                let from = a.saturating_sub(CELL);
                let at = from + self.m[from..a + CELL].iter().position(|x| x.abs() > 0.2 * peak).unwrap_or(CELL);
                self.began = self.cells;
                self.starts.push_back((first + at as i64) * DEC as i64)
            }
            self.strong.push_back(e);
            if self.strong.len() > BEFORE {
                self.strong.pop_front();
            }
            self.cells += 1
        }
    }
    fn grain(&mut self, speed: f64, pull: &mut dyn FnMut(&mut [f32], &mut [f32])) {
        let (h, r) = (self.h as i64, self.r as i64);
        if self.cold {
            self.cold = false;
            self.ensure(0, 4 * h + 2 * r, pull);
            self.s = 0;
            self.nominal = 0.0;
            self.ol.copy_from_slice(&self.l[..self.h]);
            self.or.copy_from_slice(&self.rr[..self.h]);
            self.have = self.h;
            self.at = 0;
            return;
        }
        self.nominal += speed * h as f64;
        let natural = self.s + h;
        // a grain is heard most in its middle, at the end of this block: there it is where the input is then
        let want = (self.nominal + (speed - 1.0) * h as f64).round() as i64;
        let lo = natural.min(want - r).min(self.nominal as i64).max(0);
        self.ensure(lo.max(self.base), (want + r).max(natural) + 2 * h + DEC as i64, pull);
        let (nominal, base) = (self.nominal.round() as i64, self.base);
        while self.starts.front().is_some_and(|x| *x < nominal) {
            self.heard = self.starts.pop_front().unwrap_or(self.heard)
        }
        // what begins next, and in how many frames of the output its time is
        let next = self.starts.front().map(|x| (*x, ((*x as f64 - self.nominal) / speed).round() as i64));
        if let Some((x, o)) = next.filter(|n| n.1 < h && n.0 - n.1 >= base) {
            self.starts.pop_front();
            self.heard = x;
            return self.begin(natural, x - o, o as usize);
        }
        // it is not heard before its time, and what began is not heard twice
        let most = next.map_or(i64::MAX, |(x, o)| x - o.min(2 * h));
        let least = if want < self.heard + ENDS as i64 { self.heard + ENDS as i64 } else { i64::MIN };
        let s = if (want - natural).abs() <= 1 && (speed - 1.0).abs() < 1e-9 { natural } else { self.search(natural, want, least.min(most), most) };
        let (a, b) = ((natural - self.base) as usize, (s - self.base) as usize);
        for i in 0..self.h {
            let f = self.fade[i];
            self.ol[i] = self.l[a + i] + (self.l[b + i] - self.l[a + i]) * f;
            self.or[i] = self.rr[a + i] + (self.rr[b + i] - self.rr[a + i]) * f;
        }
        self.s = s;
        self.have = self.h;
        self.at = 0;
    }
    /// The grain from `s` on, in which something begins after `o` frames: what was before ends there.
    fn begin(&mut self, natural: i64, s: i64, o: usize) {
        let (a, b) = ((natural - self.base) as usize, (s - self.base) as usize);
        let from = o.saturating_sub(ENDS);
        let over = (o - from).max(ENDS / 4);
        for i in 0..self.h {
            let f = (i as f32 + 0.5 - from as f32).clamp(0.0, over as f32) / over as f32;
            self.ol[i] = self.l[a + i] + (self.l[b + i] - self.l[a + i]) * f;
            self.or[i] = self.rr[a + i] + (self.rr[b + i] - self.rr[a + i]) * f;
        }
        self.s = s;
        self.have = self.h;
        self.at = 0;
    }
    /// Start near `want` (no less than `least`, no more than `most`) whose beginning continues the signal at `natural` best.
    fn search(&self, natural: i64, want: i64, least: i64, most: i64) -> i64 {
        let d = DEC as i64;
        let n = self.h / DEC;
        let a = ((natural - self.base) / d) as usize;
        let t = &self.m[a..a + n];
        let last = (self.len / DEC - n - 1) as i64;
        let of = |s: i64| (s.clamp(self.base, self.base + last * d) - self.base) / d;
        let (lo, hi) = (of((want - self.r as i64).clamp(least, most)), of((want + self.r as i64).clamp(least, most)));
        let (mut best, mut at) = (f32::MIN, want);
        let mut e: f32 = self.m[lo as usize..lo as usize + n].iter().map(|x| x * x).sum();
        for k in lo..=hi {
            let w = &self.m[k as usize..k as usize + n];
            // a slight preference for the nominal position decides between equal matches
            let dev = (k * d + self.base - want) as f32 / self.r as f32;
            // (and where nothing is to be continued, in silence, it is the nominal one)
            let c = dot(t, w) / (e + 1e-9).sqrt() * (1.0 - 0.03 * dev * dev) - 1e-6 * dev * dev;
            if c > best {
                best = c;
                at = k * d + self.base;
            }
            e += self.m[k as usize + n].powi(2) - self.m[k as usize].powi(2);
            e = e.max(0.0);
        }
        // full-rate refinement
        let a = (natural - self.base) as usize;
        let (mut best, mut fine) = (f32::MIN, at);
        for s in at - d + 1..at + d {
            let b = s - self.base;
            if b < 0 || b as usize + self.h > self.len {
                continue;
            }
            let b = b as usize;
            let (xl, xr, yl, yr) = (&self.l[a..a + self.h], &self.rr[a..a + self.h], &self.l[b..b + self.h], &self.rr[b..b + self.h]);
            let c = (dot(xl, yl) + dot(xr, yr)) / (dot(yl, yl) + dot(yr, yr) + 1e-9).sqrt();
            if c > best {
                best = c;
                fine = s;
            }
        }
        fine
    }
}

/// How well time-domain splicing works at one place: (best normalized correlation 0..1, energy) of a 20 ms template against its
/// surroundings. Near 1 for speech and monophonic sources, low for polyphonic music and noise. `seg` is 85 ms of mono audio
/// ([`SPLICE_SEG`] frames at 48 kHz, scaled with the rate by the caller).
pub fn splice_quality(seg: &[f32]) -> (f32, f32) {
    const D: usize = SPLICE_SEG / 1024;
    let mut x = [0.0f32; 1024];
    let k = seg.len() / 1024;
    let k = if k == 0 { D } else { k };
    let mut last = 0.0;
    for (i, o) in x.iter_mut().enumerate() {
        let v = seg.get(i * k..(i + 1) * k).map_or(0.0, |c| c.iter().sum::<f32>() / k as f32);
        // gentle whitening so that bass alone does not decide
        *o = v - 0.8 * last;
        last = v;
    }
    let t = &x[392..632];
    let et = dot(t, t);
    if et < 1e-8 {
        return (0.0, 0.0);
    }
    let mut q = 0.0;
    for d in [-131i64, 127] {
        let mut best = 0.0f32;
        for lag in -150..=150i64 {
            let a = 392 + d + lag;
            if !(0..=1024 - 240).contains(&a) || (a - 392).abs() < 24 {
                continue;
            }
            let w = &x[a as usize..a as usize + 240];
            best = best.max(dot(t, w) / (et * dot(w, w)).sqrt().max(1e-12));
        }
        q += 0.5 * best;
    }
    (q, et)
}
pub const SPLICE_SEG: usize = 4096;
/// Decides from several [`splice_quality`] probes: true for speech and dynamic monophonic sources (many near-perfect splice points, strongly
/// varying quality); false for polyphonic, sustained or noisy material.
pub fn prefers_splicing(v: &[(f32, f32)]) -> bool {
    let top = v.iter().fold(0.0f32, |m, x| m.max(x.1));
    let live = || v.iter().filter(|x| x.1 > top * 1e-3 && x.1 > 0.0);
    let n = live().count();
    if n == 0 {
        return false;
    }
    let w: f32 = live().map(|x| x.1.sqrt()).sum();
    let mean = live().map(|x| x.0 * x.1.sqrt()).sum::<f32>() / w;
    let sd = (live().map(|x| (x.0 - mean).powi(2) * x.1.sqrt()).sum::<f32>() / w).sqrt();
    let good = live().filter(|x| x.0 > 0.9).count() as f32 / n as f32;
    good > 0.18 && sd > 0.14
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    #[test]
    fn unity_is_transparent_and_speed_is_exact() {
        for speed in [1.0, 0.5, 1.5, 2.0] {
            let mut w = Wsola::new(48000.0);
            let mut fed = 0usize;
            let (mut out, mut blk) = (vec![], ([0.0f32; 333], [0.0f32; 333]));
            let sig = |i: usize| ((2.0 * PI * 220.0 * i as f64 / 48000.0).sin() * 0.5) as f32;
            for _ in 0..600 {
                let (l, r) = (&mut blk.0, &mut blk.1);
                w.process(speed, l, r, &mut |a, b| {
                    for (x, y) in a.iter_mut().zip(b.iter_mut()) {
                        *x = sig(fed);
                        *y = -*x;
                        fed += 1;
                    }
                });
                out.extend_from_slice(l);
                assert!(l.iter().zip(r.iter()).all(|(a, b)| (a + b).abs() < 1e-6));
            }
            let n = out.len();
            assert!((fed as f64 - n as f64 * speed).abs() < 6000.0, "consumption");
            if speed == 1.0 {
                assert!((0..n).all(|i| out[i] == sig(i)));
            }
            // pitch: zero crossings per second
            let z = out[4800..n].windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / ((n - 4800) as f64 / 48000.0);
            assert!((z - 220.0).abs() < 1.5, "{speed}: {z} Hz");
            let pk = out[4800..].chunks(480).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).fold(f32::MAX, f32::min);
            assert!(pk > 0.45, "{speed}: level dips to {pk}");
        }
    }
    /// What comes out of `x` at each of these speeds, one after the other for so many frames of the output.
    fn played(x: &[f32], speeds: &[(f64, usize)]) -> Vec<f32> {
        let (mut w, mut at, mut out, mut last) = (Wsola::new(48000.0), 0, vec![], None);
        for (v, n) in speeds {
            if let Some(l) = last.replace(*v) {
                w.retime(l, *v)
            }
            let (mut l, mut r) = (vec![0.0; *n], vec![0.0; *n]);
            for (l, r) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                w.process(*v, l, r, &mut |a, b| {
                    for (a, b) in a.iter_mut().zip(b) {
                        *a = x.get(at).copied().unwrap_or(0.0);
                        *b = *a;
                        at += 1
                    }
                })
            }
            out.extend(l)
        }
        out
    }
    /// Where something louder than `over` begins after 15 ms of less.
    fn starts(x: &[f32], over: f32) -> Vec<usize> {
        let (mut v, mut last) = (vec![], -10_000i64);
        for (i, s) in x.iter().enumerate() {
            if s.abs() > over {
                if i as i64 - last > 720 {
                    v.push(i)
                }
                last = i as i64
            }
        }
        v
    }
    /// Beeps of 30 ms at uneven distances, in silence or in a steady tone, and where they begin.
    fn beeps(secs: usize, tone: f32) -> (Vec<f32>, Vec<usize>) {
        let mut x: Vec<f32> = (0..secs * 48000).map(|i| tone * (i as f32 * 0.0288).sin()).collect();
        let (mut at, mut v, mut k) = (20_000, vec![], 1u64);
        while at + 4000 < x.len() {
            for i in 0..1440 {
                x[at + i] += 0.5 * (i as f32 * 0.131).cos()
            }
            v.push(at);
            k = k * 48271 % 0x7fff_ffff;
            at += 16_000 + (k % 20_011) as usize
        }
        (x, v)
    }
    /// What begins is heard at its time at every speed, once: pictures go by it.
    #[test]
    fn what_begins_is_heard_at_its_time() {
        for tone in [0.0, 0.03] {
            let (x, at) = beeps(40, tone);
            for speed in [0.25, 0.5, 0.75, 0.9, 1.1, 1.25, 1.5, 2.0, 3.0, 4.0] {
                let n = ((x.len() as f64 / speed) as usize).min(48000 * 40);
                let is = starts(&played(&x, &[(speed, n)]), 0.15);
                let want: Vec<f64> = at.iter().map(|a| *a as f64 / speed).filter(|a| *a < n as f64 - 2000.0).collect();
                let off: Vec<f64> = is.iter().zip(&want).map(|(i, w)| (*i as f64 - w) / 48.0).collect();
                let most = off.iter().copied().fold(0.0, |m: f64, x| if x.abs() > m.abs() { x } else { m });
                println!("at {speed} in {tone}: {} beeps, {:+.2} ms in the middle, {most:+.2} ms at most", off.len(), off.iter().sum::<f64>() / off.len() as f64);
                assert_eq!(is.iter().filter(|i| (**i as f64) < n as f64 - 2000.0).count(), want.len(), "at {speed} in {tone}: each is heard once");
                assert!(most.abs() <= 1.5, "at {speed} in {tone}: {off:.1?}");
            }
        }
    }
    /// Also when the speed has just changed, and when it is 1 again.
    #[test]
    fn what_begins_is_heard_at_its_time_behind_a_change() {
        let (x, at) = beeps(40, 0.0);
        let parts = [(1.0, 100_000), (2.0, 200_000), (1.0, 150_000), (0.5, 300_000), (1.5, 200_000), (1.0, 200_000)];
        let is = starts(&played(&x, &parts), 0.15);
        let time = |a: usize| {
            let (mut from, mut out) = (0.0, 0.0);
            for (v, n) in parts {
                if (a as f64) < from + v * n as f64 {
                    return Some(out + (a as f64 - from) / v);
                }
                (from, out) = (from + v * n as f64, out + n as f64)
            }
            None
        };
        let want: Vec<f64> = at.iter().filter_map(|a| time(*a)).collect();
        assert!(is.len() + 1 >= want.len() && is.len() <= want.len() && is.len() > 20, "{} of {}", is.len(), want.len());
        let off: Vec<f64> = is.iter().zip(&want).map(|(i, w)| (*i as f64 - w) / 48.0).collect();
        // (a block of the output is under way when the speed changes: ten milliseconds of it go on as they were)
        assert!(off.iter().filter(|x| x.abs() > 1.5).count() <= 1, "{off:.1?}");
    }
    /// A steady tone has no beginning but its own, however low, and noise has none.
    #[test]
    fn nothing_begins_in_what_goes_on() {
        let mut k = 1u64;
        let noise = |_: usize| {
            k = k * 48271 % 0x7fff_ffff;
            (k as f32 / 0x7fff_ffff as f32 - 0.5) * 0.5
        };
        let waves: Vec<(&str, Vec<f32>)> = vec![
            ("40 Hz", (0..96000).map(|i| 0.5 * (i as f32 * 0.005236).sin()).collect()),
            ("110 Hz with overtones", (0..96000).map(|i| (1..6).map(|h| 0.2 * (i as f32 * 0.0144 * h as f32).sin() / h as f32).sum()).collect()),
            ("pulses of a voice at 90 Hz", (0..96000).map(|i| 0.7 * (-((i % 533) as f32) / 160.0).exp() * ((i % 533) as f32 * 0.09).sin()).collect()),
            ("noise", (0..96000).map(noise).collect()),
        ];
        for (name, x) in waves {
            let mut w = Wsola::new(48000.0);
            let (mut n, mut at) = (0, 0);
            let (mut l, mut r) = (vec![0.0; 480], vec![0.0; 480]);
            for _ in 0..100 {
                w.process(1.5, &mut l, &mut r, &mut |a, b| {
                    for (a, b) in a.iter_mut().zip(b) {
                        *a = x.get(at).copied().unwrap_or(0.0);
                        *b = *a;
                        at += 1
                    }
                });
                n = n.max(w.began)
            }
            assert!(n < 30, "{name}: something begins at {n} ms")
        }
    }
}
