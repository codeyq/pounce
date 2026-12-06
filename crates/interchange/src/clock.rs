//! Frame numbers ↔ timecode labels.
use pn_base::*;
use pn_model::{MediaInfo, Sequence};

/// A time code: whose frames it counts, whether it leaves out numbers, and what it shows at the beginning.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Clock {
    pub rate: FrameRate,
    pub drop: bool,
    /// Label frame number of time zero.
    pub start: i64,
}
impl Clock {
    pub fn new(rate: FrameRate, drop: bool, start: i64) -> Self {
        Clock { rate, drop: drop && can_drop(rate), start }
    }
    pub fn of(s: &Sequence) -> Self {
        Clock::new(s.rate, s.drop_frame, s.rate.to_frame_round(s.start_tc))
    }
    /// Another way of counting that shows the same at the beginning.
    pub(crate) fn counted(self, rate: FrameRate, drop: bool) -> Self {
        let drop = drop && can_drop(rate);
        Clock::new(rate, drop, self.rate.same_timecode(self.start, self.drop, rate, drop).unwrap_or(self.start))
    }
    /// It keeps with the clock on the wall: whole frames a second, or numbers that are left out.
    pub(crate) fn keeps(self) -> bool {
        self.drop || !self.rate.is_ntsc()
    }
    /// The source's own timecode, counted at `rate` (the timeline's) from the media start.
    pub(crate) fn of_media(m: &MediaInfo, rate: FrameRate) -> Self {
        let start = m.start_tc.unwrap_or(0);
        match m.tc_rate {
            Some(own) if own != rate => Clock::new(rate, false, convert_label(start, own, m.drop_frame, rate)),
            _ => Clock::new(rate, m.drop_frame, start),
        }
    }
    /// Label of frame `n` after time zero, wrapped at midnight.
    pub(crate) fn label(self, n: i64) -> String {
        self.rate.timecode((self.start + n).rem_euclid(day(self.rate, self.drop)), self.drop)
    }
}
pub(crate) fn can_drop(rate: FrameRate) -> bool {
    rate.is_ntsc() && rate.nominal() % 30 == 0
}
/// Frames in 24 hours of labels.
pub(crate) fn day(rate: FrameRate, drop: bool) -> i64 {
    parse_label(rate, "24:00:00:00", drop).unwrap_or(i64::MAX).max(1)
}
/// "01:00:00:00"; ';' or ',' or `drop` selects drop frame counting where the rate has it. Refuses fields out of range.
pub(crate) fn parse_label(rate: FrameRate, tc: &str, drop: bool) -> Option<i64> {
    let tc = tc.trim();
    let parts: Vec<&str> = tc.trim_start_matches(['-', '+']).split([':', ';', '.', ',']).collect();
    let shaped = parts.len() == 4 && parts.iter().all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    if !shaped || parts[3].parse::<i64>().ok()? >= rate.nominal() || parts[1..3].iter().any(|p| p.parse::<u32>().is_ok_and(|v| v > 59)) {
        return None;
    }
    let drop = can_drop(rate) && (drop || tc.contains([';', ',']));
    let sign = if tc.starts_with('-') { "-" } else { "" };
    let label = format!("{sign}{}:{}:{}{}{}", parts[0], parts[1], parts[2], if drop { ';' } else { ':' }, parts[3]);
    rate.parse_timecode(&label).map(|p| p.0)
}
/// The same label ("01:00:00:12") counted at another rate; the frame field is scaled to the nearest frame.
pub(crate) fn convert_label(frame: i64, from: FrameRate, drop: bool, to: FrameRate) -> i64 {
    let label = from.timecode(frame.abs(), drop);
    let seconds = from.parse_timecode(&label.replace(';', ":")).map_or(0, |p| p.0);
    let (s, f) = (seconds / from.nominal(), seconds % from.nominal());
    let n = s * to.nominal() + mul_div(f, to.nominal(), from.nominal());
    if frame < 0 { -n } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DF: FrameRate = FrameRate::new(30000, 1001);
    #[test]
    fn labels() {
        let c = Clock::new(DF, true, 107_892);
        assert_eq!((c.label(0).as_str(), c.label(1800).as_str()), ("01:00:00;00", "01:01:00;02"));
        assert_eq!(parse_label(DF, "01:01:00;02", false), Some(107_892 + 1800));
        assert_eq!(parse_label(DF, "01:01:00:02", true), Some(107_892 + 1800), "a drop frame list reads ':' as drop frame too");
        assert_eq!(Clock::new(FrameRate::new(24, 1), true, 0), Clock::new(FrameRate::new(24, 1), false, 0));
        assert_eq!(parse_label(FrameRate::new(25, 1), "00:00:01:24", false), Some(49));
        for bad in ["", "1", "00:00:01:25", "00:61:00:00", "a:b:c:d", "00:00:00:00:00", "0000:00:00:00", "é0:00:00:00"] {
            assert_eq!(parse_label(FrameRate::new(25, 1), bad, false), None, "{bad}");
        }
        assert_eq!(Clock::new(FrameRate::new(25, 1), false, 25 * 86_400 - 1).label(1), "00:00:00:00");
        assert_eq!(Clock::new(FrameRate::new(24000, 1001), false, 86_400).label(24), "01:00:01:00");
        assert_eq!(Clock::new(FrameRate::new(60000, 1001), true, 0).label(3600), "00:01:00;04");
    }
    #[test]
    fn converts_labels() {
        let p = FrameRate::new(24, 1);
        assert_eq!(convert_label(86_400, p, false, FrameRate::new(60, 1)), 216_000);
        assert_eq!(convert_label(86_412, p, false, FrameRate::new(60, 1)), 216_030);
        assert_eq!(convert_label(1800, DF, true, FrameRate::new(30, 1)), 1802);
    }
}
