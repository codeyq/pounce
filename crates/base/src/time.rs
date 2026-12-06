//! Exact time. All time is i64 "flicks" (1/705_600_000 s): exact for 24/25/30/48/50/60/90/100/120 fps, their 1000/1001
//! variants, and 44.1/48/88.2/96/192 kHz audio. Range ±414 years.
use serde::{Deserialize, Serialize};
use std::ops::*;

pub const FLICKS: i64 = 705_600_000;

/// What is not negative in figures, at least so many: `{:0width$}` without a formatter.
pub fn digits(o: &mut String, v: i64, width: usize) {
    let (mut b, mut k, mut v) = ([b'0'; 20], 20, v.unsigned_abs());
    while v > 0 {
        k -= 1;
        b[k] = b'0' + (v % 10) as u8;
        v /= 10
    }
    let k = k.min(20 - width.min(20));
    o.extend(b[k..].iter().map(|c| *c as char))
}
/// What does not fit becomes the last time there is: far away, never wrapped around to somewhere else.
fn fit(v: i128) -> i64 {
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}
/// a * num where that is far from the end of 64 bits: the times of everything shorter than some fifty hours. A division of 128 bits is fifty of 64.
#[inline]
fn near(a: i64, num: i64) -> Option<i64> {
    a.checked_mul(num).filter(|p| p.unsigned_abs() < 1 << 62)
}
/// a * num / den, rounded to nearest (ties away from zero); what is between is never cut off.
pub fn mul_div(a: i64, num: i64, den: i64) -> i64 {
    if let (Some(p), 1..0x2000_0000_0000_0000) = (near(a, num), den) {
        return if p >= 0 { (p + den / 2) / den } else { -((-p + den / 2) / den) };
    }
    mul_div_wide(a, num, den)
}
fn mul_div_wide(a: i64, num: i64, den: i64) -> i64 {
    let (mut p, mut d) = (a as i128 * num as i128, den as i128);
    if d < 0 {
        p = -p;
        d = -d;
    }
    let h = d / 2;
    fit(if p >= 0 { (p + h) / d } else { -((-p + h) / d) })
}
pub fn mul_div_floor(a: i64, num: i64, den: i64) -> i64 {
    match (near(a, num), den) {
        (Some(p), 1..) => p.div_euclid(den),
        _ => fit((a as i128 * num as i128).div_euclid(den as i128)),
    }
}
pub fn mul_div_ceil(a: i64, num: i64, den: i64) -> i64 {
    match (near(a, num), den) {
        (Some(p), 1..) => -(-p).div_euclid(den),
        _ => fit(-(-(a as i128) * num as i128).div_euclid(den as i128)),
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(pub i64);
impl Time {
    pub const ZERO: Time = Time(0);
    pub const MAX: Time = Time(i64::MAX);
    pub const SECOND: Time = Time(FLICKS);
    pub fn from_secs(s: f64) -> Time {
        Time((s * FLICKS as f64).round() as i64)
    }
    pub fn secs(self) -> f64 {
        self.0 as f64 / FLICKS as f64
    }
    /// From integer units of 1/scale second (MP4 timescale, sample rate).
    pub fn from_scale(v: i64, scale: i64) -> Time {
        Time(mul_div(v, FLICKS, scale))
    }
    pub fn to_scale(self, scale: i64) -> i64 {
        mul_div(self.0, scale, FLICKS)
    }
    pub fn to_scale_floor(self, scale: i64) -> i64 {
        mul_div_floor(self.0, scale, FLICKS)
    }
    pub fn mul_f64(self, f: f64) -> Time {
        // exact for small rationals so that speed 1/2, 2, 1/3 ... never drift
        if let Some((n, d)) = small_ratio(f) { Time(mul_div(self.0, n, d)) } else { Time((self.0 as f64 * f).round() as i64) }
    }
    pub fn abs(self) -> Time {
        Time(self.0.saturating_abs())
    }
    /// 0:01:02.345
    pub fn clock(self) -> String {
        let neg = if self.0 < 0 { "-" } else { "" };
        let ms = mul_div_floor(self.0.saturating_abs(), 1000, FLICKS);
        let s = ms / 1000;
        format!("{}{}:{:02}:{:02}.{:03}", neg, s / 3600, s / 60 % 60, s % 60, ms % 1000)
    }
}
/// f ≈ n/d with d ≤ 1000 to within 1e-12 relative → exact integer math.
pub fn small_ratio(f: f64) -> Option<(i64, i64)> {
    if !f.is_finite() || f.abs() > 1e6 {
        return None;
    }
    let (mut h0, mut h1, mut k0, mut k1) = (0i64, 1i64, 1i64, 0i64);
    let mut x = f.abs();
    for _ in 0..24 {
        let a = x.floor();
        let (h2, k2) = (a as i64 * h1 + h0, a as i64 * k1 + k0);
        if k2 > 1000 {
            break;
        }
        (h0, h1, k0, k1) = (h1, h2, k1, k2);
        if (h1 as f64 / k1 as f64 - f.abs()).abs() <= 1e-12 * f.abs().max(1e-12) {
            return Some((if f < 0.0 { -h1 } else { h1 }, k1));
        }
        let frac = x - a;
        if frac < 1e-15 {
            break;
        }
        x = 1.0 / frac;
    }
    None
}
impl Add for Time {
    type Output = Time;
    fn add(self, o: Time) -> Time {
        Time(self.0.saturating_add(o.0))
    }
}
impl Sub for Time {
    type Output = Time;
    fn sub(self, o: Time) -> Time {
        Time(self.0.saturating_sub(o.0))
    }
}
impl Neg for Time {
    type Output = Time;
    fn neg(self) -> Time {
        Time(self.0.saturating_neg())
    }
}
impl AddAssign for Time {
    fn add_assign(&mut self, o: Time) {
        *self = *self + o
    }
}
impl SubAssign for Time {
    fn sub_assign(&mut self, o: Time) {
        *self = *self - o
    }
}
impl Mul<i64> for Time {
    type Output = Time;
    fn mul(self, k: i64) -> Time {
        Time(self.0.saturating_mul(k))
    }
}
impl Div<i64> for Time {
    type Output = Time;
    fn div(self, k: i64) -> Time {
        Time(self.0.saturating_div(k))
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct FrameRate {
    pub num: i32,
    pub den: i32,
}
impl Default for FrameRate {
    fn default() -> Self {
        FrameRate { num: 24, den: 1 }
    }
}
impl From<FrameRate> for String {
    fn from(r: FrameRate) -> String {
        if r.den == 1 { r.num.to_string() } else { format!("{}/{}", r.num, r.den) }
    }
}
impl TryFrom<String> for FrameRate {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        FrameRate::parse(&s).ok_or_else(|| format!("bad frame rate '{s}'"))
    }
}
impl FrameRate {
    pub const fn new(num: i32, den: i32) -> Self {
        FrameRate { num, den }
    }
    pub fn fps(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    /// 30 for 29.97.
    pub fn nominal(self) -> i64 {
        ((self.num + self.den / 2) / self.den).max(1) as i64
    }
    pub fn frame_dur(self) -> Time {
        Time(mul_div(FLICKS, self.den as i64, self.num as i64))
    }
    /// Rounds up so that to_frame(from_frame(f)) == f for any rate.
    pub fn from_frame(self, f: i64) -> Time {
        Time(mul_div_ceil(f, FLICKS * self.den as i64, self.num as i64))
    }
    /// Index of the frame containing t.
    pub fn to_frame(self, t: Time) -> i64 {
        mul_div_floor(t.0, self.num as i64, FLICKS * self.den as i64)
    }
    pub fn to_frame_round(self, t: Time) -> i64 {
        mul_div(t.0, self.num as i64, FLICKS * self.den as i64)
    }
    pub fn snap(self, t: Time) -> Time {
        self.from_frame(self.to_frame_round(t))
    }
    pub fn snap_down(self, t: Time) -> Time {
        self.from_frame(self.to_frame(t))
    }
    pub fn is_ntsc(self) -> bool {
        self.den == 1001
    }
    /// Nearest standard rate within 0.02 %, else milli-fps rational.
    pub fn from_f64(f: f64) -> Option<FrameRate> {
        if !(0.01..1e5).contains(&f) {
            return None;
        }
        const STD: [(i32, i32); 27] = [
            (24000, 1001),
            (24, 1),
            (25, 1),
            (30000, 1001),
            (30, 1),
            (48000, 1001),
            (48, 1),
            (50, 1),
            (60000, 1001),
            (60, 1),
            (100, 1),
            (120000, 1001),
            (120, 1),
            (240000, 1001),
            (240, 1),
            (15, 1),
            (12, 1),
            (90, 1),
            (10, 1),
            (72, 1),
            (96, 1),
            (200, 1),
            (400, 1),
            (480, 1),
            (480000, 1001),
            (960, 1),
            (960000, 1001),
        ];
        let best = STD.iter().map(|&(n, d)| FrameRate::new(n, d)).min_by(|a, b| (a.fps() - f).abs().total_cmp(&(b.fps() - f).abs()))?;
        if (best.fps() - f).abs() / f < 0.0002 {
            return Some(best);
        }
        let n = (f * 1000.0).round() as i64;
        let (mut a, mut b) = (n, 1000i64);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Some(FrameRate::new((n / a) as i32, (1000 / a) as i32))
    }
    /// "23.976", "30000/1001", "60".
    pub fn parse(s: &str) -> Option<FrameRate> {
        let s = s.trim();
        if let Some((a, b)) = s.split_once('/') {
            let (a, b) = (a.trim().parse::<i32>().ok()?, b.trim().parse::<i32>().ok()?);
            // 48/2 is 24: rates are compared by their numbers
            let (mut x, mut y) = (a, b);
            while y > 0 {
                (x, y) = (y, x % y)
            }
            return (a > 0 && b > 0).then(|| FrameRate::new(a / x, b / x));
        }
        let d = s.parse::<f64>().ok()?;
        for (v, n) in [(23.98, 24000), (29.97, 30000), (47.95, 48000), (59.94, 60000), (119.88, 120000)] {
            if (d - v).abs() < 0.0061 && (d - (n as f64 / 1001.0)).abs() < 0.01 {
                return Some(FrameRate::new(n, 1001));
            }
        }
        FrameRate::from_f64(d)
    }
    /// Drop-frame time code is counted at this rate (29.97, 59.94, 119.88: SMPTE ST 12-1).
    pub fn has_drop_frame(self) -> bool {
        self.drop_count() > 0
    }
    fn drop_count(self) -> i64 {
        if self.den != 1001 || self.nominal() % 30 != 0 { 0 } else { self.nominal() / 15 }
    }
    /// SMPTE timecode; drop only applies to 29.97/59.94/119.88.
    pub fn timecode(self, frame: i64, drop: bool) -> String {
        let (neg, mut f) = (frame < 0, frame.abs());
        let (n, dc) = (self.nominal(), if drop { self.drop_count() } else { 0 });
        if dc > 0 {
            let per_min = n * 60 - dc;
            let per10 = per_min * 10 + dc;
            let (d, m) = (f / per10, f % per10);
            f += dc * 9 * d;
            if m >= dc {
                f += dc * ((m - dc) / per_min);
            }
        }
        let (ff, s) = (f % n, f / n);
        let (sg, sep) = (if neg { "-" } else { "" }, if dc > 0 { ';' } else { ':' });
        let w = if n >= 100 { 3 } else { 2 };
        let mut o = String::with_capacity(16);
        o.push_str(sg);
        for (i, v) in [s / 3600, s / 60 % 60, s % 60].into_iter().enumerate() {
            if i > 0 {
                o.push(':')
            }
            digits(&mut o, v, 2)
        }
        o.push(sep);
        digits(&mut o, ff, w);
        o
    }
    /// Accepts "01:00:00:00", ';' or ',' = drop, packed digits ("1000" = 10:00). Returns (frame, drop); None when it is not a
    /// timecode or later than `Time` reaches.
    pub fn parse_timecode(self, tc: &str) -> Option<(i64, bool)> {
        let tc = tc.trim();
        let (neg, tc) = match tc.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, tc.strip_prefix('+').unwrap_or(tc)),
        };
        if tc.is_empty() || !tc.bytes().any(|c| c.is_ascii_digit()) || !tc.bytes().all(|c| c.is_ascii_digit() || b":;.,".contains(&c)) {
            return None;
        }
        let drop = tc.contains([';', ',']);
        let mut parts: Vec<String> = tc.split([':', ';', '.', ',']).map(str::to_string).collect();
        if parts.len() == 1 {
            let d = format!("{:0>8}", parts[0]);
            if d.len() > 9 {
                return None;
            }
            let l = d.len();
            parts = vec![d[..l - 6].into(), d[l - 6..l - 4].into(), d[l - 4..l - 2].into(), d[l - 2..].into()];
        }
        if parts.len() > 4 {
            return None;
        }
        while parts.len() < 4 {
            parts.insert(0, "0".into());
        }
        let mut p = [0i64; 4];
        for (i, s) in parts.iter().enumerate() {
            p[i] = if s.is_empty() { 0 } else { s.parse().ok().filter(|v| *v < 100_000_000)? };
        }
        let dc = if drop { self.drop_count() } else { 0 };
        let mins = p[0] * 60 + p[1];
        // a label that drop frame leaves out means the first one after it
        if dc > 0 && mins % 10 != 0 && p[2] == 0 && p[3] < dc {
            p[3] = dc
        }
        let total = (mins * 60 + p[2]) * self.nominal() + p[3] - dc * (mins - mins / 10);
        let fits = total as i128 * FLICKS as i128 * self.den as i128 / self.num as i128 <= i64::MAX as i128 / 2;
        fits.then_some((if neg { -total } else { total }, dc > 0))
    }
    /// The frame that has the same time code at another rate: the same hours, minutes and seconds, the place inside of the second in proportion. What a timeline
    /// shows at a moment is what a movie and a file of captions of it begin with there (docs/FORMATS.md, Time code).
    pub fn same_timecode(self, frame: i64, drop: bool, to: FrameRate, to_drop: bool) -> Option<i64> {
        let label = self.timecode(frame, drop);
        let (head, ff) = label.split_at(label.rfind([':', ';'])?);
        let ff = ff[1..].parse::<i64>().ok()? * to.nominal() / self.nominal().max(1);
        Some(to.parse_timecode(&format!("{head}{}{ff:02}", if to_drop { ';' } else { ':' }))?.0)
    }
}
impl std::fmt::Display for FrameRate {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.num % self.den == 0 {
            return write!(f, "{}", self.num / self.den);
        }
        let s = format!("{:.3}", self.fps());
        f.write_str(s.trim_end_matches('0'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flicks_exact() {
        for (n, d) in
            [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1), (120000, 1001), (120, 1), (100, 1)]
        {
            let r = FrameRate::new(n, d);
            assert_eq!(r.frame_dur().0 as i128 * n as i128, FLICKS as i128 * d as i128);
            for f in [0i64, 1, 59, 1_000_000, -5, 123_456_789] {
                assert_eq!(r.to_frame(r.from_frame(f)), f);
                assert_eq!(r.to_frame(Time(r.from_frame(f).0 - 1)), f - 1);
            }
        }
        let odd = FrameRate::new(29733, 1000);
        for f in (-100..100_000).step_by(37) {
            assert_eq!(odd.to_frame(odd.from_frame(f)), f);
            assert_eq!(odd.to_frame(Time(odd.from_frame(f).0 - 1)), f - 1);
        }
        assert_eq!(Time::from_scale(48000, 48000), Time::SECOND);
        assert_eq!(Time::from_scale(123_457, 44100).to_scale(44100), 123_457);
        assert_eq!(Time(900).mul_f64(1.0 / 3.0), Time(300));
        assert_eq!(small_ratio(0.5), Some((1, 2)));
        assert_eq!(small_ratio(-2.0), Some((-2, 1)));
        assert_eq!(small_ratio(std::f64::consts::PI), None);
        assert_eq!(small_ratio(0.0), Some((0, 1)));
    }
    #[test]
    fn products_that_fit_are_the_wide_ones() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |bits: u32| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x as i64) >> (64 - bits)).max(i64::MIN + 1)
        };
        for k in 0..200_000u32 {
            let (a, n) = (next(8 + k % 56), next(8 + k / 7 % 40));
            let d = match k % 5 {
                0 => 1,
                1 => n.max(1),
                2 => -next(30).max(1),
                _ => next(8 + k / 11 % 50).abs().max(1),
            };
            let (p, w) = (a as i128 * n as i128, d as i128);
            assert_eq!(mul_div(a, n, d), mul_div_wide(a, n, d), "{a} {n} {d}");
            assert_eq!(mul_div_floor(a, n, d), fit(p.div_euclid(w)), "{a} {n} {d}");
            assert_eq!(mul_div_ceil(a, n, d), fit(-(-p).div_euclid(w)), "{a} {n} {d}");
        }
        for a in [i64::MIN + 1, -1, 0, 1, (1 << 62) - 1, 1 << 62, i64::MAX] {
            for n in [0, 1, -1, 2, 60000, 705_600_000] {
                assert_eq!(mul_div(a, n, 1001), mul_div_wide(a, n, 1001));
                assert_eq!(mul_div_floor(a, n, 1001), fit((a as i128 * n as i128).div_euclid(1001)));
            }
        }
    }
    #[test]
    fn figures() {
        for v in [0, 1, 9, 10, 99, 100, 12345, i64::MAX] {
            for w in [1, 2, 3, 8] {
                let mut o = String::from("x");
                digits(&mut o, v, w);
                assert_eq!(o, format!("x{v:0w$}"));
            }
        }
        for (f, r) in [(0, 24), (86399, 25), (-1, 30), (100 * 3600 * 25 + 7, 25), (119, 120)] {
            let (n, g) = (r as i64, i64::abs(f));
            let w = if n >= 100 { 3 } else { 2 };
            let s = g / n;
            let want = format!("{}{:02}:{:02}:{:02}:{:0w$}", if f < 0 { "-" } else { "" }, s / 3600, s / 60 % 60, s % 60, g % n);
            assert_eq!(FrameRate::new(r, 1).timecode(f, false), want);
        }
    }
    #[test]
    fn timecode() {
        let r = FrameRate::new(30000, 1001);
        for (f, s) in [(0, "00:00:00;00"), (1799, "00:00:59;29"), (1800, "00:01:00;02"), (17982, "00:10:00;00"), (107892, "01:00:00;00")] {
            assert_eq!(r.timecode(f, true), s);
        }
        for r in [r, FrameRate::new(60000, 1001)] {
            for f in (0..300_000).step_by(7) {
                assert_eq!(r.parse_timecode(&r.timecode(f, true)).unwrap().0, f);
            }
        }
        let p = FrameRate::new(24, 1);
        assert_eq!(p.timecode(86400, false), "01:00:00:00");
        assert_eq!(p.parse_timecode("01:00:00:00"), Some((86400, false)));
        assert_eq!(p.parse_timecode("1000").unwrap().0, 240);
        assert_eq!(p.parse_timecode("ab"), None);
        assert_eq!((r.parse_timecode("00:01:00;00"), r.parse_timecode("00:10:00;00")), (Some((1800, true)), Some((17982, true))));
        assert_eq!(p.timecode(-24, false), "-00:00:01:00");
    }
    #[test]
    fn nothing_wraps() {
        let r = FrameRate::new(24, 1);
        assert_eq!(r.parse_timecode("99999999:00:00:00"), None);
        assert!(r.parse_timecode("99:59:59:23").is_some() && r.parse_timecode("99999:00:00:00").is_some());
        assert_eq!((Time::from_scale(i64::MAX / 4, 1), Time::from_scale(i64::MIN / 4, 1)), (Time::MAX, Time(i64::MIN)));
        assert_eq!((r.from_frame(i64::MAX), r.from_frame(i64::MIN), r.to_frame(Time::MAX) > 0), (Time::MAX, Time(i64::MIN), true));
        for (a, n, d) in [(i64::MAX, 3, 2), (i64::MAX, i64::MAX, 1), (i64::MIN, i64::MAX, 7)] {
            for f in [mul_div, mul_div_floor, mul_div_ceil] {
                assert_eq!(f(a, n, d), if a > 0 { i64::MAX } else { i64::MIN });
            }
        }
        assert_eq!(
            (-Time(i64::MIN), Time(i64::MIN).abs(), Time::MAX * 3, Time(i64::MIN) / -1, r.snap(Time::MAX)),
            (Time::MAX, Time::MAX, Time::MAX, Time::MAX, Time::MAX)
        );
        assert_eq!(mul_div_ceil(-7, 1, 2), -3);
        assert!(!Time(i64::MIN).clock().is_empty());
    }
    #[test]
    fn rates() {
        for (s, n, d) in [
            ("23.976", 24000, 1001),
            ("59.94", 60000, 1001),
            ("60", 60, 1),
            ("30000/1001", 30000, 1001),
            ("23.98", 24000, 1001),
            ("25", 25, 1),
            ("24", 24, 1),
        ] {
            assert_eq!(FrameRate::parse(s), Some(FrameRate::new(n, d)), "{s}");
        }
        assert_eq!(FrameRate::parse("x"), None);
        assert_eq!(FrameRate::from_f64(59.9401), Some(FrameRate::new(60000, 1001)));
        assert_eq!(FrameRate::new(24000, 1001).to_string(), "23.976");
        let j = serde_json::to_string(&FrameRate::new(30000, 1001)).unwrap();
        assert_eq!(j, "\"30000/1001\"");
        assert_eq!(serde_json::from_str::<FrameRate>(&j).unwrap(), FrameRate::new(30000, 1001));
    }
}
