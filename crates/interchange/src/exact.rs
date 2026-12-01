//! Exact conversions between the numbers found in documents and flicks, with bounds that no document can exceed.
use pn_base::*;

/// Longest time a document may express (1000 h). Everything read from outside is checked against it, so that sums, and products with the fastest
/// speed, cannot overflow.
pub(crate) const LIMIT: Time = Time(FLICKS * 3600 * 1000);
/// Fastest and slowest speed that is taken over.
pub(crate) const SPEEDS: std::ops::RangeInclusive<f64> = 0.001..=1000.0;

/// Without overflow at the ends of the range, where `abs` has one.
pub(crate) fn within(t: Time, limit: Time) -> bool {
    (-limit.0..=limit.0).contains(&t.0)
}
pub(crate) fn bounded(flicks: i128) -> Option<Time> {
    (flicks.unsigned_abs() <= LIMIT.0 as u128).then_some(Time(flicks as i64))
}
/// num / den rounded to nearest, ties away from zero; den > 0.
fn div_round(num: i128, den: i128) -> i128 {
    if num >= 0 { (num + den / 2) / den } else { -((-num + den / 2) / den) }
}

/// t × num / den, refused when it leaves the limit.
pub(crate) fn scale(t: Time, num: Time, den: Time) -> Option<Time> {
    if den.0 == 0 {
        return None;
    }
    let (n, d) = (t.0 as i128 * num.0 as i128, den.0 as i128);
    bounded(if d < 0 { div_round(-n, -d) } else { div_round(n, d) })
}
/// "1001/24000s", "5s", "2.5s", "-3/2s", with or without the trailing s.
pub(crate) fn parse_secs(s: &str) -> Option<Time> {
    let s = s.trim();
    let s = s.strip_suffix('s').unwrap_or(s).trim_end();
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let ((n, np), (d, dp)) = (decimal(n)?, decimal(d)?);
    if d <= 0 {
        return None;
    }
    // (n / 10^np) / (d / 10^dp)
    let num = n.checked_mul(FLICKS as i128)?.checked_mul(10i128.checked_pow(dp)?)?;
    bounded(div_round(num, d.checked_mul(10i128.checked_pow(np)?)?))
}
/// Decimal digits as (value × 10^places, places).
fn decimal(s: &str) -> Option<(i128, u32)> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let frac = frac.get(..frac.len().min(9))?;
    if (int.is_empty() && frac.is_empty()) || int.len() > 18 || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v: i128 = format!("{int}{frac}").parse().ok()?;
    Some((if neg { -v } else { v }, frac.len() as u32))
}
/// Reduced rational seconds: "0s", "5s", "1001/24000s". The denominator always fits 32 bits because flicks do.
pub(crate) fn secs(t: Time) -> String {
    let g = gcd(t.0.unsigned_abs(), FLICKS as u64).max(1) as i64;
    let (n, d) = (t.0 / g, FLICKS / g);
    if d == 1 { format!("{n}s") } else { format!("{n}/{d}s") }
}
pub(crate) fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A rate as a rational: exact for integers and the NTSC family, however truncated ("23.976", 29.97).
pub(crate) fn rate_ratio(rate: f64) -> Option<(i64, i64)> {
    if !rate.is_finite() || rate <= 0.0 || rate > 4e9 {
        return None;
    }
    if rate.fract() == 0.0 {
        return Some((rate as i64, 1));
    }
    let nominal = (rate * 1.001).round();
    if nominal >= 1.0 && (rate * 1.001 - nominal).abs() < nominal * 1e-7 {
        return Some((nominal as i64 * 1000, 1001));
    }
    FrameRate::parse(&rate.to_string()).map(|r| (r.num as i64, r.den as i64))
}
/// `value` units of den/num seconds.
pub(crate) fn from_units(value: f64, num: i64, den: i64) -> Option<Time> {
    if !value.is_finite() || value.abs() > 1e17 || num <= 0 || den <= 0 {
        return None;
    }
    let (int, frac) = (value.trunc(), value.fract());
    let whole = (int as i128).checked_mul(den as i128 * FLICKS as i128)?;
    let part = (frac * den as f64 * FLICKS as f64).round() as i128;
    bounded(div_round(whole.checked_add(part)?, num as i128))
}
/// Frame `n` of `rate`, refused when it lies outside the limit.
pub(crate) fn frame_time(rate: FrameRate, n: i64) -> Option<Time> {
    let secs = n as f64 / rate.fps();
    (secs.abs() <= LIMIT.secs()).then(|| rate.from_frame(n))
}
pub(crate) fn on_grid(rate: FrameRate, t: Time) -> bool {
    rate.snap(t) == t
}

/// a / b as the plainest number that is indistinguishable from it when both are whole flicks: a small fraction, else a short decimal.
pub(crate) fn time_ratio(a: Time, b: Time) -> f64 {
    if b.0 == 0 {
        return 0.0;
    }
    let (x, tol) = (a.0 as f64 / b.0 as f64, 0.75 * (1.0 + (a.0 as f64 / b.0 as f64).abs()) / (b.0 as f64).abs());
    let (lo, hi) = (x - tol - x.abs() * f64::EPSILON, x + tol + x.abs() * f64::EPSILON);
    let decimal = || (1..=9).map(|k| 10f64.powi(k)).map(|s| (x * s).round() / s).find(|r| (lo..=hi).contains(r));
    simplest(lo, hi).or_else(decimal).unwrap_or(x)
}
/// The fraction with the smallest denominator (≤ 1000) in [lo, hi].
pub(crate) fn simplest(lo: f64, hi: f64) -> Option<f64> {
    if !(lo.is_finite() && hi.is_finite()) || lo > hi {
        return None;
    }
    if lo < 0.0 {
        return if hi >= 0.0 { Some(0.0) } else { simplest(-hi, -lo).map(|x| -x) };
    }
    // continued fraction descent: the first integer inside the interval ends it
    let (mut lo, mut hi) = (lo, hi);
    let (mut h, mut k) = ([0i64, 1i64], [1i64, 0i64]);
    for _ in 0..32 {
        let a = lo.ceil();
        let last = a <= hi;
        let step = if last { a } else { lo.floor() };
        if step > 1e9 {
            return None;
        }
        (h, k) = ([h[1], step as i64 * h[1] + h[0]], [k[1], step as i64 * k[1] + k[0]]);
        if k[1] > 1000 || h[1] > 1_000_000_000 {
            return None;
        }
        if last {
            return Some(h[1] as f64 / k[1] as f64);
        }
        (lo, hi) = (1.0 / (hi - step), 1.0 / (lo - step));
    }
    None
}
/// Factor as percent text. The decimal point is moved in the text, so nothing is rounded: `from_percent(&percent(x)) == Some(x)`.
pub(crate) fn percent(x: f64) -> String {
    move_point(&x.to_string(), 2)
}
pub(crate) fn from_percent(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('%').trim_end();
    if !s.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let x = if s.bytes().all(|b| b.is_ascii_digit() || b"+-.".contains(&b)) {
        move_point(s, -2).parse().ok()?
    } else {
        s.parse::<f64>().ok()? / 100.0
    };
    Some(x).filter(|x: &f64| x.is_finite())
}
fn move_point(s: &str, by: i32) -> String {
    let (sign, digits) = match s.strip_prefix(['-', '+']) {
        Some(d) => (if s.starts_with('-') { "-" } else { "" }, d),
        None => ("", s),
    };
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let pad = "0".repeat(by.unsigned_abs() as usize);
    let (all, at) = if by > 0 { (format!("{int}{frac}{pad}"), int.len() + by as usize) } else { (format!("{pad}{int}{frac}"), int.len()) };
    let (int, frac) = all.split_at(at);
    let (int, frac) = (int.trim_start_matches('0'), frac.trim_end_matches('0'));
    let int = if int.is_empty() { "0" } else { int };
    if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
}
/// Placement of a transition as the fraction before the cut, rounded so that the renderer never starts later than `before`.
pub(crate) fn align_of(before: Time, dur: Time) -> f32 {
    if dur.0 <= 0 {
        return 0.0;
    }
    let a = (before.0 as f64 / dur.0 as f64) as f32;
    let a = if dur.mul_f64(a as f64) < before { a.next_up() } else { a };
    a.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rational_seconds() {
        assert_eq!(scale(Time(10), Time(1), Time(-4)), Some(Time(-3)));
        assert_eq!((scale(LIMIT, LIMIT, Time(1)), scale(Time(1), Time(1), Time::ZERO)), (None, None));
        assert_eq!(parse_secs("1001/24000s"), Some(FrameRate::new(24000, 1001).frame_dur()));
        assert_eq!(parse_secs("5s"), Some(Time::SECOND * 5));
        assert_eq!(parse_secs(" 2.5 s"), Some(Time(FLICKS * 5 / 2)));
        assert_eq!(parse_secs("-3/2s"), Some(Time(-FLICKS * 3 / 2)));
        for bad in ["", "s", "1/0s", "1/-2s", "x", "9999999999999999999999s", "1e9s", "1/2/3s", "NaNs", "99999999999999s", "é"] {
            assert_eq!(parse_secs(bad), None, "{bad}");
        }
        for (n, d) in [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (50, 1), (60000, 1001), (60, 1), (120000, 1001)] {
            let r = FrameRate::new(n, d);
            for f in [0i64, 1, 7, 1001, 86_400, 5_184_000, -13] {
                assert_eq!(parse_secs(&secs(r.from_frame(f))), Some(r.from_frame(f)), "{n}/{d} {f}");
            }
        }
        assert_eq!(secs(FrameRate::new(30000, 1001).frame_dur()), "1001/30000s");
    }
    #[test]
    fn units() {
        let ntsc = 24000.0 / 1001.0;
        assert_eq!(rate_ratio(ntsc), Some((24000, 1001)));
        assert_eq!(rate_ratio(23.976), Some((24000, 1001)));
        assert_eq!(rate_ratio(15000.0 / 1001.0), Some((15000, 1001)));
        assert_eq!(rate_ratio(12.5), Some((25, 2)));
        assert_eq!(rate_ratio(48000.0), Some((48000, 1)));
        assert_eq!(rate_ratio(705_600_000.0), Some((705_600_000, 1)));
        assert_eq!(from_units(86400.0, 24000, 1001), Some(FrameRate::new(24000, 1001).from_frame(86400)));
        assert_eq!(from_units(0.5, 24, 1), Some(Time(FLICKS / 48)));
        for bad in [f64::NAN, f64::INFINITY, 1e300, -1e18] {
            assert_eq!(from_units(bad, 24, 1), None);
        }
        assert_eq!(from_units(1e16, 24, 1), None);
        assert!(rate_ratio(0.0).is_none() && rate_ratio(-24.0).is_none() && rate_ratio(1e300).is_none());
    }
    #[test]
    fn simplest_fraction() {
        assert_eq!(simplest(0.33, 0.34), Some(1.0 / 3.0));
        assert_eq!(simplest(1.99, 2.01), Some(2.0));
        assert_eq!(simplest(-0.51, -0.49), Some(-0.5));
        assert_eq!(simplest(0.972_98, 0.973_02), Some(577.0 / 593.0));
        assert_eq!(simplest(f64::NAN, 1.0), None);
        assert_eq!(simplest(1e300, 2e300), None);
        assert_eq!(time_ratio(Time(FLICKS * 2), Time(FLICKS * 3)), 2.0 / 3.0);
        for (n, d) in [(1i64, 3i64), (973, 1000), (25, 24), (1001, 1000), (7, 13)] {
            let b = Time(FLICKS * 10 + 12_345);
            assert_eq!(time_ratio(Time(mul_div(b.0, n, d)), b), n as f64 / d as f64);
        }
        let b = Time(FLICKS * 10);
        assert_eq!(time_ratio(b.mul_f64(1.234_567_8), b), 1.234_567_8);
    }
    #[test]
    fn percent_round_trip() {
        for x in [1.0 / 3.0, 0.973, 2.0, 1.234_567_8, 0.07, 1e-3, 99.99, -1.5, 0.0, 2.0 / 3.0, 1e-9] {
            assert_eq!(from_percent(&percent(x)), Some(x));
        }
        for (x, s) in [(2.0, "200"), (0.5, "50"), (-0.005, "-0.5"), (1.234, "123.4"), (0.0, "0")] {
            assert_eq!(percent(x), s);
        }
        for (s, x) in [("50 %", Some(0.5)), ("1e2", Some(1.0)), ("+7.5", Some(0.075)), ("x", None), ("", None), ("NaN", None), ("-", None)]
        {
            assert_eq!(from_percent(s), x, "{s}");
        }
        let dur = FrameRate::new(24000, 1001).from_frame(12);
        for f in 0..=12 {
            let before = FrameRate::new(24000, 1001).from_frame(f);
            let a = align_of(before, dur);
            let got = dur.mul_f64(a as f64);
            assert!(got >= before && (got - before).0 < 200, "{f}: {}", (got - before).0);
        }
    }
}
