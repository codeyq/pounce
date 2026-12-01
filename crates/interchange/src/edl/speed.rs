//! Speeds in an EDL are known twice, both rounded: frames per second in the M2 line and source frames per record frame.
use crate::exact::simplest;
use pn_base::*;

/// M2 text of a speed: source frames per second.
pub(super) fn m2(speed: f64, rate: FrameRate) -> String {
    let fps = speed * rate.fps();
    let sign = if fps < 0.0 { "-" } else { "" };
    let tenths = fps.abs() * 10.0;
    if (tenths - tenths.round()).abs() < 1e-6 { format!("{sign}{:05.1}", fps.abs()) } else { format!("{sign}{:07.3}", fps.abs()) }
}
/// The simplest speed that agrees with the M2 value (written with `decimals`) and with `src` source frames over `rec` record frames.
pub(super) fn recover(m2: f64, decimals: u32, src: i64, rec: i64, rate: FrameRate) -> f64 {
    // the last digit is rounded by some writers and cut off by others
    let (lo, hi) = ((src as f64 - 0.5) / rec as f64, (src as f64 + 0.5) / rec as f64);
    let unit = 10f64.powi(-(decimals.min(6) as i32));
    let (least, most) = (m2.abs() - 0.51 * unit, m2.abs() + unit);
    let sign = if m2 < 0.0 { -1.0 } else { 1.0 };
    // some writers count in nominal frames (48.0 for double speed at 23.976), others in real ones (47.952)
    for fps in [rate.fps(), rate.nominal() as f64] {
        let (a, b) = ((least / fps).max(lo), (most / fps).min(hi));
        if rec > 0 && src > 0 && a <= b {
            // a value that is a plain fraction as written is meant that way
            let plain = m2.abs() / fps;
            let plain =
                simplest(plain - 1e-9, plain + 1e-9).filter(|p| (lo..=hi).contains(p) && (1..=100).any(|d| (p * d as f64).fract() == 0.0));
            return sign * plain.or_else(|| simplest(a, b)).unwrap_or((a + b) * 0.5);
        }
    }
    let near = |fps: f64| simplest(least / fps, most / fps).unwrap_or(m2.abs() / fps);
    let ratio = src as f64 / rec.max(1) as f64;
    let (real, nominal) = (near(rate.fps()), near(rate.nominal() as f64));
    sign * if (real - ratio).abs() <= (nominal - ratio).abs() { real } else { nominal }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovers() {
        for (n, d) in [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (60, 1)] {
            let rate = FrameRate::new(n, d);
            for s in [2.0, 0.5, 1.5, 0.25, 1.0 / 3.0, 4.0, 25.0 / 24.0, -1.0, -2.0] {
                for rec in [12i64, 48, 119, 1000] {
                    let text = m2(s, rate);
                    let decimals = text.split('.').nth(1).map_or(0, |x| x.len()) as u32;
                    let src = (rec as f64 * f64::abs(s)).round() as i64;
                    let got = recover(text.parse().unwrap(), decimals, src, rec, rate);
                    assert!((got - s).abs() < 2e-3, "{rate} {s} {rec} {text}: {got}");
                    if rec >= 48 {
                        assert_eq!(got, s, "{rate} {rec} {text}");
                    }
                }
            }
        }
        // nominal counting of another writer
        assert_eq!(recover(48.0, 1, 200, 100, FrameRate::new(24000, 1001)), 2.0);
        // the two sources disagree: the M2 value decides
        assert_eq!(recover(50.0, 1, 100, 100, FrameRate::new(25, 1)), 2.0);
        assert!(recover(0.0, 1, 0, 0, FrameRate::new(25, 1)).is_finite());
        assert_eq!(
            (m2(2.0, FrameRate::new(24, 1)), m2(-1.0, FrameRate::new(25, 1)), m2(2.0, FrameRate::new(24000, 1001))),
            ("048.0".into(), "-025.0".into(), "047.952".into())
        );
    }
}
