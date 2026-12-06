//! Times of ITU-R BS.2076-2 5.11: "hh:mm:ss.zzzzz", with as many decimals as there are, and "hh:mm:ss.nnnnnSfffff", a fraction of the second.

/// A time in samples, and whether it falls exactly on one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub at: u64,
    pub exact: bool,
}
/// The decimals that are written at most: what needs more is written as a fraction.
const DECIMALS: u32 = 9;

/// Of `rate` samples in a second; the nearest one.
pub fn read(s: &str, rate: u32) -> Option<Time> {
    let mut parts = s.trim().splitn(3, ':');
    let whole = |t: &str, most: u64| t.parse::<u64>().ok().filter(|n| *n < most && !t.starts_with('+')).map(u128::from);
    let (h, m) = (whole(parts.next()?, 1 << 32)?, whole(parts.next()?, 60)?);
    let last = parts.next()?;
    let (s, fraction) = last.split_once('.').unwrap_or((last, "0"));
    let seconds = (h * 60 + m) * 60 + whole(s, 61)?;
    let (n, of) = match fraction.split_once('S') {
        Some((n, of)) => (whole(n, 1 << 32)?, whole(of, 1 << 32)?),
        // (nobody can hear what stands behind the eighteenth decimal)
        None if fraction.is_empty() => (0, 1),
        None => {
            let f = fraction.get(..fraction.len().min(18))?;
            (whole(f, u64::MAX)?, 10u128.pow(f.len() as u32))
        }
    };
    if of == 0 || n >= of {
        return None;
    }
    let samples = (seconds * of + n) * rate as u128;
    Some(Time { at: ((samples + of / 2) / of).try_into().ok()?, exact: samples.is_multiple_of(of) })
}
/// Exact: in decimals where they end, else as samples of the rate.
pub fn write(at: u64, rate: u32) -> String {
    let (s, n, rate) = (at / rate as u64, at as u128 % rate as u128, rate as u128);
    let mut o = format!("{:02}:{:02}:{:02}.", s / 3600, s / 60 % 60, s % 60);
    let decimals = (5..=DECIMALS).find(|d| n * 10u128.pow(*d) % rate == 0);
    o += &match decimals {
        Some(d) => format!("{:0w$}", n * 10u128.pow(d) / rate, w = d as usize),
        None => format!("{n:05}S{rate:05}"),
    };
    o
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The examples of ITU-R BS.2076-2 5.11.
    #[test]
    fn times_of_the_recommendation() {
        let want = Time { at: (3600 + 34 * 60 + 16) * 48000 + 12000, exact: true };
        assert_eq!(read("01:34:16.25000", 48000), Some(want));
        assert_eq!(read("01:34:16.12000S48000", 48000), Some(want));
        assert_eq!(write(want.at, 48000), "01:34:16.25000");
        assert_eq!(write(1, 48000), "00:00:00.00001S48000");
        assert_eq!(write(3, 48000), "00:00:00.0000625");
        // five decimals are enough for the nearest sample
        assert_eq!(read("00:00:00.00002", 48000), Some(Time { at: 1, exact: false }));
        assert_eq!(read("00:00:07", 48000), Some(Time { at: 336000, exact: true }));
    }
    #[test]
    fn what_is_written_is_read_as_the_same_sample() {
        for rate in [44100, 48000, 88200, 96000, 192000, 47952] {
            for n in (0..3000).chain([u32::MAX as u64, 86399 * rate as u64 + 1]) {
                assert_eq!(read(&write(n, rate), rate), Some(Time { at: n, exact: true }), "{n} of {rate}");
            }
        }
    }
    #[test]
    fn what_is_no_time_is_refused() {
        for s in [
            "",
            ":",
            "::",
            "1:2",
            "00:00:00.-5",
            "00:00:00.1S0",
            "00:00:00.5S5",
            "00:61:00.0",
            "00:00:00.x",
            "99999999999999999999:00:00.0",
            "a:b:c",
            "00:00:00.é",
        ] {
            assert_eq!(read(s, 48000), None, "{s}");
        }
    }
}
