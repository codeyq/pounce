//! RationalTime and TimeRange.
use crate::exact;
use pn_base::*;
use serde_json::{Value, json};

/// Exact rates stated by our own metadata; a float equal to one of them means that rate.
#[derive(Debug, Default)]
pub(super) struct Rates(Vec<FrameRate>);
impl Rates {
    pub fn know(&mut self, r: FrameRate) {
        if r.num > 0 && r.den > 0 && !self.0.contains(&r) && self.0.len() < 64 {
            self.0.push(r);
        }
    }
    pub fn rate(&self, v: &Value) -> Option<FrameRate> {
        let f = v.get("rate")?.as_f64()?;
        if let Some(r) = self.0.iter().find(|r| r.fps() == f) {
            return Some(*r);
        }
        let (n, d) = exact::rate_ratio(f)?;
        Some(FrameRate::new(i32::try_from(n).ok()?, i32::try_from(d).ok()?))
    }
    /// A RationalTime.
    pub fn time(&self, v: &Value) -> Option<Time> {
        let (value, rate) = (v.get("value")?.as_f64()?, self.rate(v)?);
        if value.fract() == 0.0 && value.abs() < 9e15 {
            return exact::frame_time(rate, value as i64);
        }
        exact::from_units(value, rate.num as i64, rate.den as i64)
    }
    /// A TimeRange as (start, duration).
    pub fn range(&self, v: &Value) -> Option<(Time, Time)> {
        Some((self.time(v.get("start_time")?)?, self.time(v.get("duration")?).filter(|d| d.0 >= 0)?))
    }
    /// Rate of a time when it is a picture rate.
    pub fn frame_rate(&self, v: &Value) -> Option<FrameRate> {
        self.rate(v).filter(|r| crate::build::sane_rate(*r))
    }
}
/// In the first rate that holds the time exactly; sample-accurate or flick-accurate when none does.
pub(super) fn rational(t: Time, rates: &[FrameRate]) -> Value {
    const FINE: [FrameRate; 2] = [FrameRate::new(48_000, 1), FrameRate::new(FLICKS as i32, 1)];
    let rate = rates.iter().chain(&FINE).find(|r| exact::on_grid(**r, t)).unwrap_or(&FINE[1]);
    json!({"OTIO_SCHEMA": "RationalTime.1", "rate": rate.fps(), "value": rate.to_frame_round(t) as f64})
}
pub(super) fn range(start: Time, dur: Time, rates: &[FrameRate]) -> Value {
    json!({"OTIO_SCHEMA": "TimeRange.1", "duration": rational(dur, rates), "start_time": rational(start, rates)})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_both_ways() {
        let film = FrameRate::new(24000, 1001);
        let odd = FrameRate::new(29_733, 1000);
        let mut rates = Rates::default();
        rates.know(odd);
        for t in [
            film.from_frame(86_400),
            film.from_frame(1),
            Time(1),
            Time::ZERO,
            odd.from_frame(12_345),
            Time::from_scale(77, 48_000),
            film.from_frame(-3),
        ] {
            for list in [&[film][..], &[odd, film], &[]] {
                assert_eq!(rates.time(&rational(t, list)), Some(t), "{t:?} {list:?}");
            }
        }
        assert_eq!(rational(film.from_frame(10), &[film])["value"], 10.0);
        let bad = [
            json!(null),
            json!({"rate": 0, "value": 1}),
            json!({"rate": 24, "value": 1e300}),
            json!({"rate": "x", "value": 1}),
            json!({"rate": 1e-300, "value": 1}),
        ];
        for v in bad {
            assert_eq!(rates.time(&v), None, "{v}");
        }
    }
}
