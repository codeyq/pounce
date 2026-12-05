//! Linear time code: the 80-bit words of SMPTE ST 12-1:2008 § 9 (with Amendment 1:2013), biphase mark, written and read.
//!
//! Where the bits lie (ST 12-1:2008 § 9.2, tables 2 to 5; bit 0 is sent first, and of every group its lowest bit):
//!
//!   0-3 units of frames      8-9 tens of frames       10 drop frame            11 colour frame
//!   16-19 units of seconds   24-26 tens of seconds    32-35 units of minutes   40-42 tens of minutes
//!   48-51 units of hours     56-57 tens of hours
//!   binary groups 4-7, 12-15, 20-23, 28-31, 36-39, 44-47, 52-55, 60-63
//!   flags (table 3)         30-frame  25-frame  24-frame
//!     polarity correction      27        59        27
//!     BGF0                     43        27        43
//!     BGF1                     58        58        58
//!     BGF2                     59        43        59
//!   synchronisation word, bits 64 to 79 (table 5): 0 0 1 1 1 1 1 1 1 1 1 1 1 1 0 1
//!
//! Biphase mark (§ 9.3): a transition at every boundary of a bit and one more in the middle of a one. Polarity correction (§ 9.2.3): every word has an
//! even number of zeros, so that every word begins with the same edge. 80 bits fill a word (§ 9.4); above 30 frames a second a word is a pair of frames
//! (§ 9.1, § 12.1; 48 frames: Amendment 1:2013), and the first transition of bit 0 is the start of its frame, or of the first one of the pair (§ 9.5). Rise
//! and fall 40 µs ± 10 µs from 10 to 90 % (§ 9.6.1). Read backwards, the synchronisation word comes first and turned round (§ 9.2.5).
use crate::dsp::biquad::{Coefs, lowpass};
use pn_base::FrameRate;

/// Bits 64 to 79, bit 64 the lowest.
pub const SYNC: u16 = 0xBFFC;
const WORD: u128 = (1 << 80) - 1;

/// Which column of table 3: where the polarity correction bit and the flags of the binary groups lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Of24,
    Of25,
    Of30,
}
impl Count {
    /// Of frames that a second counts (48 and 60 count pairs).
    pub fn of(nominal: i64) -> Option<Count> {
        match nominal {
            24 | 48 => Some(Count::Of24),
            25 | 50 => Some(Count::Of25),
            30 | 60 => Some(Count::Of30),
            _ => None,
        }
    }
    pub fn frames(self) -> u8 {
        match self {
            Count::Of24 => 24,
            Count::Of25 => 25,
            Count::Of30 => 30,
        }
    }
    /// The polarity correction bit, and BGF0, BGF1, BGF2.
    fn places(self) -> (usize, [usize; 3]) {
        match self {
            Count::Of25 => (59, [27, 58, 43]),
            _ => (27, [43, 58, 59]),
        }
    }
}

/// What a word says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Word {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
    pub drop: bool,
    pub color: bool,
    /// The eight binary groups, four bits each, the first in the lowest bits.
    pub user: u32,
    /// BGF0, BGF1, BGF2 in bits 0, 1, 2.
    pub flags: u8,
}
impl Word {
    /// The word of a frame (of a pair above 30 frames a second) counted from midnight at a rate of words.
    pub fn of(frame: i64, rate: FrameRate, drop: bool) -> Word {
        let drop = drop && drop_counts(rate);
        let t = rate.timecode(frame.rem_euclid(per_day(rate, drop)), drop);
        let n: Vec<u8> = t.split([':', ';']).map(|x| x.parse().unwrap_or(0)).collect();
        Word { hours: n[0], minutes: n[1], seconds: n[2], frames: n[3], drop, ..Word::default() }
    }
    /// The frame that it labels, counted from midnight at a rate of words. None: a label that its count does not have (a dropped one, a frame
    /// beyond the second).
    pub fn frame(&self, rate: FrameRate) -> Option<i64> {
        let n = rate.nominal();
        if self.frames as i64 >= n || self.drop && !drop_counts(rate) {
            return None;
        }
        if self.drop && self.seconds == 0 && self.minutes % 10 != 0 && (self.frames as i64) < n / 15 {
            return None;
        }
        rate.parse_timecode(&self.label()).map(|x| x.0)
    }
    /// hh:mm:ss:ff, with ; before the frames of drop frame.
    pub fn label(&self) -> String {
        format!("{:02}:{:02}:{:02}{}{:02}", self.hours, self.minutes, self.seconds, if self.drop { ';' } else { ':' }, self.frames)
    }
    /// The 80 bits, bit 0 the lowest, with the polarity corrected.
    pub fn bits(&self, count: Count) -> u128 {
        let mut b: u128 = 0;
        let mut put = |at: usize, n: usize, v: u32| {
            for i in 0..n {
                if v >> i & 1 == 1 {
                    b |= 1 << (at + i)
                }
            }
        };
        let (f, s, m, h) = (self.frames as u32, self.seconds as u32, self.minutes as u32, self.hours as u32);
        for (at, n, v) in [
            (0, 4, f % 10),
            (8, 2, f / 10),
            (16, 4, s % 10),
            (24, 3, s / 10),
            (32, 4, m % 10),
            (40, 3, m / 10),
            (48, 4, h % 10),
            (56, 2, h / 10),
        ] {
            put(at, n, v)
        }
        put(10, 1, self.drop as u32);
        put(11, 1, self.color as u32);
        for g in 0..8 {
            put(4 + 8 * g, 4, self.user >> (4 * g) & 15)
        }
        let (pol, bgf) = count.places();
        for (k, at) in bgf.into_iter().enumerate() {
            put(at, 1, (self.flags >> k & 1) as u32)
        }
        b |= (SYNC as u128) << 64;
        if b.count_ones() % 2 == 1 {
            b |= 1 << pol
        }
        b
    }
    /// What 80 bits say, when every digit is one; the flags as `count` has them where it is known.
    pub fn read(b: u128, count: Option<Count>) -> Option<Word> {
        let get = |at: usize, n: usize| (b >> at) as u32 & ((1 << n) - 1);
        let digits = [
            (get(0, 4), 9),
            (get(8, 2), 3),
            (get(16, 4), 9),
            (get(24, 3), 5),
            (get(32, 4), 9),
            (get(40, 3), 5),
            (get(48, 4), 9),
            (get(56, 2), 2),
        ];
        if digits.iter().any(|(v, most)| v > most) || (b >> 64) as u16 != SYNC {
            return None;
        }
        let d = |k: usize| digits[k].0 as u8;
        let w = Word {
            frames: d(1) * 10 + d(0),
            seconds: d(3) * 10 + d(2),
            minutes: d(5) * 10 + d(4),
            hours: d(7) * 10 + d(6),
            drop: get(10, 1) == 1,
            color: get(11, 1) == 1,
            user: (0..8).fold(0, |u, g| u | get(4 + 8 * g, 4) << (4 * g)),
            flags: count.map_or(0, |c| c.places().1.iter().enumerate().fold(0, |f, (k, at)| f | (get(*at, 1) as u8) << k)),
        };
        (w.hours < 24 && w.frames < 30).then_some(w)
    }
}
/// Drop frame counts only at 30 000/1001 (§ 5.2.2) and pairs of 60 000/1001.
pub fn drop_counts(rate: FrameRate) -> bool {
    rate.is_ntsc() && rate.nominal() % 30 == 0
}
/// The rate of pairs of frames: 30 000/1001 of 60 000/1001.
pub fn halved(rate: FrameRate) -> FrameRate {
    if rate.num % 2 == 0 { FrameRate::new(rate.num / 2, rate.den) } else { FrameRate::new(rate.num, rate.den * 2) }
}
/// Frames of a day: what comes after 23:59:59 is 00:00:00 again.
pub fn per_day(rate: FrameRate, drop: bool) -> i64 {
    let n = rate.nominal();
    // of drop frame, ten minutes leave out n / 15 labels in nine of them (§ 5.2.2)
    if drop && drop_counts(rate) { 144 * (n * 600 - n / 15 * 9) } else { n * 86_400 }
}

// ------------------------------------------------------------------ written
/// Time code as sound: words one after the other from a frame on, at a rate of words, as fast as the clock or faster.
pub struct Writer {
    rate: FrameRate,
    drop: bool,
    count: Count,
    sample_rate: f64,
    peak: f32,
    speed: f64,
    first: i64,
    user: u32,
    /// Samples written.
    at: i64,
    /// The word whose bits are kept.
    cached: (i64, u128),
    /// Of a whole transition, in bits.
    ramp: f64,
}
/// Of a transition shaped as half a cosine, the part from 10 % to 90 %.
const TEN_TO_NINETY: f64 = 0.590_334;
impl Writer {
    /// Word 0 is `first` (frames, or pairs, from midnight); half of full scale; 40 µs from 10 to 90 %.
    pub fn new(rate: FrameRate, drop: bool, sample_rate: u32, first: i64) -> Writer {
        let count = Count::of(rate.nominal()).unwrap_or(Count::Of30);
        let mut w = Writer {
            rate,
            drop: drop && drop_counts(rate),
            count,
            sample_rate: sample_rate as f64,
            peak: 0.5,
            speed: 1.0,
            first,
            user: 0,
            at: 0,
            cached: (i64::MIN, 0),
            ramp: 0.0,
        };
        w.rise(40e-6);
        w
    }
    pub fn level(mut self, peak: f32) -> Self {
        self.peak = peak;
        self
    }
    pub fn speed(mut self, speed: f64) -> Self {
        self.speed = speed;
        self
    }
    pub fn user(mut self, user: u32) -> Self {
        self.user = user;
        self
    }
    /// From 10 to 90 %, in seconds.
    pub fn rise(&mut self, secs: f64) {
        self.ramp = secs / TEN_TO_NINETY * 80.0 * self.rate.fps();
    }
    pub fn rate(&self) -> FrameRate {
        self.rate
    }
    /// From now on word 0 is `frame`, and the next sample lies `into` samples after its beginning (before it, when it is less than 0: silence until then).
    pub fn seek(&mut self, frame: i64, into: i64) {
        (self.first, self.at, self.cached) = (frame, into, (i64::MIN, 0));
    }
    /// The word that frame `k` after the first one has.
    pub fn word(&self, k: i64) -> Word {
        Word { user: self.user, ..Word::of(self.first + k, self.rate, self.drop) }
    }
    fn bits(&mut self, k: i64) -> u128 {
        if self.cached.0 != k {
            self.cached = (k, self.word(k).bits(self.count));
        }
        self.cached.1
    }
    /// The level of a half of a bit: transitions at the start of every bit and in the middle of a one; every word begins low and goes up.
    fn level_of(&mut self, k: i64, half: i64) -> f32 {
        let b = self.bits(k);
        let bit = half / 2;
        let ones = (b & ((1u128 << bit) - 1)).count_ones() as i64 + if half % 2 == 1 { (b >> bit & 1) as i64 } else { 0 };
        if (bit + 1 + ones) % 2 == 1 { 1.0 } else { -1.0 }
    }
    /// Whether there is a transition at the start of a half.
    fn turns(&mut self, k: i64, half: i64) -> bool {
        half % 2 == 0 || self.bits(k) >> (half / 2) & 1 == 1
    }
    pub fn fill(&mut self, out: &mut [f32]) {
        let per_sample = 80.0 * self.rate.fps() * self.speed / self.sample_rate;
        let r = self.ramp.max(1e-9);
        for o in out.iter_mut() {
            let x = self.at as f64 * per_sample;
            self.at += 1;
            if x < 0.0 {
                *o = 0.0;
                continue;
            }
            let k = (x / 80.0).floor() as i64;
            let within = x - 80.0 * k as f64;
            let half = ((within * 2.0).floor() as i64).min(159);
            let here = self.level_of(k, half);
            // the nearest transition, behind or ahead, shapes the level within half of a ramp of it
            let (behind, ahead) = (within - half as f64 * 0.5, (half + 1) as f64 * 0.5 - within);
            let v = if behind < r / 2.0 && self.turns(k, half) {
                let before = if half == 0 { -1.0 } else { self.level_of(k, half - 1) };
                shape(before, here, behind / r + 0.5)
            } else if ahead < r / 2.0 {
                let (nk, nh) = if half == 159 { (k + 1, 0) } else { (k, half + 1) };
                if self.turns(nk, nh) {
                    let next = self.level_of(nk, nh);
                    shape(here, next, 0.5 - ahead / r)
                } else {
                    here
                }
            } else {
                here
            };
            *o = v * self.peak;
        }
    }
}
fn shape(a: f32, b: f32, u: f64) -> f32 {
    let w = (1.0 - (std::f64::consts::PI * u.clamp(0.0, 1.0)).cos()) * 0.5;
    a + (b - a) * w as f32
}

// ------------------------------------------------------------------ read
/// A word that was read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub word: Word,
    pub bits: u128,
    /// Sample of the first transition of bit 0, as the code runs (read backwards: the later end of its bit), from the first sample that was pushed.
    pub at: f64,
    /// Samples of a bit, over this word.
    pub bit: f64,
    pub backwards: bool,
}
/// Reads words from the sound of one channel at any level and polarity, through noise, forwards and backwards, from half to twice as fast as 24 to
/// 30 words a second. Nothing is allocated: it may run where sound is recorded.
pub struct Reader {
    sample_rate: f64,
    lp: Coefs,
    s: [f64; 2],
    /// Samples by which the filter is late.
    late: f64,
    dc: f64,
    env: f64,
    decay: f64,
    /// Which side the signal is on; None before it was on one.
    high: Option<bool>,
    prev: f64,
    n: i64,
    /// The last crossings of zero, going up and going down.
    up: f64,
    down: f64,
    edge: f64,
    /// Samples of a bit, as it is now.
    period: f64,
    half: Option<f64>,
    reg: u128,
    /// Bits in a row that belong together.
    run: u32,
    starts: [f64; 128],
    count: u64,
    shortest: f64,
    longest: f64,
    /// The last length that did not fit, and how often it came in a row.
    odd: (f64, u32),
}
impl Reader {
    pub fn new(sample_rate: u32) -> Reader {
        let sr = sample_rate as f64;
        let lp = lowpass(sr, (sr * 0.2).min(9_000.0), std::f64::consts::FRAC_1_SQRT_2);
        // the delay of the filter at low frequencies, in samples
        let late = (lp.b1 + 2.0 * lp.b2) / (lp.b0 + lp.b1 + lp.b2) - (lp.a1 + 2.0 * lp.a2) / (1.0 + lp.a1 + lp.a2);
        Reader {
            sample_rate: sr,
            lp,
            s: [0.0; 2],
            late,
            dc: 0.0,
            env: 0.0,
            decay: (-1.0 / (0.02 * sr)).exp(),
            high: None,
            prev: 0.0,
            n: 0,
            up: f64::NAN,
            down: f64::NAN,
            edge: f64::NAN,
            // halfway between a half at 21 and a whole bit at 33 words a second
            period: sr * 445e-6,
            half: None,
            reg: 0,
            run: 0,
            starts: [0.0; 128],
            count: 0,
            shortest: sr / (80.0 * 60.0) * 0.8,
            longest: sr / (80.0 * 12.0) * 1.2,
            odd: (0.0, 0),
        }
    }
    /// Samples pushed so far.
    pub fn samples(&self) -> i64 {
        self.n
    }
    pub fn push(&mut self, x: &[f32], found: &mut impl FnMut(Found)) {
        for v in x {
            let v = *v as f64;
            // no direct current
            self.dc += (v - self.dc) * 0.0005;
            let v = v - self.dc;
            let c = self.lp;
            let y = c.b0 * v + self.s[0];
            self.s[0] = c.b1 * v - c.a1 * y + self.s[1];
            self.s[1] = c.b2 * v - c.a2 * y;
            let t = self.n as f64;
            if (self.prev <= 0.0) != (y <= 0.0) || self.prev == 0.0 && y != 0.0 {
                let z = t - 1.0 + self.prev / (self.prev - y) - self.late;
                if y > 0.0 { self.up = z } else { self.down = z }
            }
            self.prev = y;
            self.env = (self.env * self.decay).max(y.abs());
            let h = 0.3 * self.env;
            if self.high != Some(true) && y > h && h > 1e-6 {
                self.high = Some(true);
                let z = self.up;
                self.transition(z, found);
            } else if self.high != Some(false) && y < -h && h > 1e-6 {
                self.high = Some(false);
                let z = self.down;
                self.transition(z, found);
            }
            self.n += 1;
        }
    }
    fn transition(&mut self, at: f64, found: &mut impl FnMut(Found)) {
        let last = std::mem::replace(&mut self.edge, at);
        let d = at - last;
        if !d.is_finite() || d < 0.3 * self.period || d > 1.6 * self.period {
            // no code, noise or another speed: what follows begins anew. Eight times the same length in a row is code at another speed (the
            // synchronisation word has 24 halves of the same length): a bit is twice as long. Else a bit is as long as at the start.
            let same = d.is_finite() && (d - self.odd.0).abs() < 0.15 * self.odd.0;
            self.odd = if same { (self.odd.0, self.odd.1 + 1) } else { (d, 1) };
            self.period = if self.odd.1 >= 8 { (2.0 * self.odd.0).clamp(self.shortest, self.longest) } else { self.sample_rate * 445e-6 };
            (self.half, self.run) = (None, 0);
            return;
        }
        self.odd.1 = 0;
        if d < 0.75 * self.period {
            self.period += (2.0 * d - self.period) * 0.1;
            match self.half.take() {
                Some(from) => self.bit(true, from, at, found),
                None => self.half = Some(last),
            }
        } else {
            self.period += (d - self.period) * 0.1;
            if self.half.take().is_some() {
                // half of a one, then a zero: one bit was lost
                self.run = 0;
            }
            self.bit(false, last, at, found);
        }
        self.period = self.period.clamp(self.shortest, self.longest);
    }
    fn bit(&mut self, one: bool, from: f64, to: f64, found: &mut impl FnMut(Found)) {
        self.reg = (self.reg >> 1 | (one as u128) << 79) & WORD;
        self.starts[(self.count % 128) as usize] = from;
        self.count += 1;
        self.run = (self.run + 1).min(1000);
        if self.run < 80 {
            return;
        }
        let first = self.starts[((self.count - 80) % 128) as usize];
        if (self.reg >> 64) as u16 == SYNC {
            if let Some(word) = Word::read(self.reg, None) {
                found(Found { word, bits: self.reg, at: first, bit: (to - first) / 80.0, backwards: false });
            }
        } else if (self.reg as u16).reverse_bits() == SYNC {
            let b = self.reg.reverse_bits() >> 48;
            if let Some(word) = Word::read(b, None) {
                found(Found { word, bits: b, at: to, bit: (to - first) / 80.0, backwards: true });
            }
        }
    }
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_come_back() {
        for (rate, drop) in [
            (FrameRate::new(24000, 1001), false),
            (FrameRate::new(25, 1), false),
            (FrameRate::new(30000, 1001), true),
            (FrameRate::new(30, 1), false),
        ] {
            let count = Count::of(rate.nominal()).unwrap();
            for f in (0..rate.nominal() * 86_400 - 2000).step_by(997) {
                let w = Word { user: 0x1234_5678, flags: (f % 8) as u8, ..Word::of(f, rate, drop) };
                let b = w.bits(count);
                // an even number of zeros (§ 9.2.3)
                assert_eq!((80 - b.count_ones()) % 2, 0);
                assert_eq!(Word::read(b, Some(count)), Some(w));
                assert_eq!(w.frame(rate), Some(f), "{}", w.label());
            }
        }
        // the labels that drop frame leaves out are none
        let r = FrameRate::new(30000, 1001);
        assert_eq!(Word { minutes: 1, frames: 1, drop: true, ..Word::default() }.frame(r), None);
        assert_eq!(Word { minutes: 10, frames: 1, drop: true, ..Word::default() }.frame(r), Some(17983));
        assert_eq!(Word::of(1800, r, true).label(), "00:01:00;02");
    }
    #[test]
    fn the_sync_word_is_that_of_table_5() {
        let v = [0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1];
        assert_eq!(v.iter().enumerate().fold(0u16, |s, (i, b)| s | (*b as u16) << i), SYNC);
    }
}
