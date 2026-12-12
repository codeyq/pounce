//! Where somebody was, and when: GPX 1.0 and 1.1 (topografix.com/GPX/1/1), as phones, watches and receivers write it. Points of tracks (`trkpt`), of routes
//! (`rtept`) and waypoints (`wpt`) that have a time; latitude and longitude are attributes in degrees (WGS 84), the time is that of UTC (ISO 8601).
use crate::xml;
use pn_base::*;

/// A place at a moment.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Point {
    /// Latitude and longitude in degrees.
    pub at: [f64; 2],
    /// Seconds since 1970 of UTC.
    pub t: f64,
}
/// The points of a file that have a time and a place, in the order of their times.
pub fn read(data: &[u8]) -> Result<Vec<Point>> {
    let root = xml::parse(data).context("the track cannot be read")?;
    ensure!(root.name.rsplit(':').next() == Some("gpx"), "this is no GPX track: it begins with <{}>", root.name);
    let mut v = vec![];
    let mut put = |e: &xml::Element| {
        let n = |k: &str| e.get(k).and_then(|x| x.trim().parse::<f64>().ok());
        let (Some(a), Some(o)) = (n("lat"), n("lon")) else { return };
        let t = e.elements().find(|c| c.name.rsplit(':').next() == Some("time")).and_then(|c| moment(&c.deep_text()));
        if let Some((t, zone)) = t.filter(|_| a.abs() <= 90.0 && o.abs() <= 180.0) {
            // (a time without its zone is that of UTC, as the format says)
            v.push(Point { at: [a, o], t: t - zone.unwrap_or(0) as f64 })
        }
    };
    let named = |e: &xml::Element, k: &str| e.name.rsplit(':').next() == Some(k);
    for e in root.elements() {
        match () {
            _ if named(e, "wpt") => put(e),
            _ if named(e, "rte") => e.elements().filter(|p| named(p, "rtept")).for_each(&mut put),
            _ if named(e, "trk") => e.elements().filter(|s| named(s, "trkseg")).flat_map(|s| s.elements().filter(|p| named(p, "trkpt"))).for_each(&mut put),
            _ => {}
        }
    }
    v.sort_by(|a, b| a.t.total_cmp(&b.t));
    Ok(v)
}
/// A moment as files write it: "2026-12-01T10:00:00Z", "2026-12-01T18:00:00.5+08:00", "2026:12:01 18:00:00" (EXIF). Seconds since 1970 of the clock that
/// wrote it, as if it were that of UTC, and the seconds that its zone is ahead of UTC, where it says them.
pub fn moment(s: &str) -> Option<(f64, Option<i64>)> {
    let s = s.trim();
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r).filter(|x| x.bytes().all(|c| c.is_ascii_digit())).and_then(|x| x.parse().ok()) };
    ensure_len(b, 19)?;
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(b[4] == b[7] && matches!(b[4], b'-' | b':') && matches!(b[10], b'T' | b't' | b' ') && b[13] == b':' && b[16] == b':') {
        return None;
    }
    if !((1..=12).contains(&mo) && (1..=31).contains(&d) && h <= 23 && mi <= 59 && se <= 60) {
        return None;
    }
    let mut rest = &s[19..];
    let mut frac = 0.0;
    if let Some(r) = rest.strip_prefix(['.', ',']) {
        let n = r.bytes().take_while(u8::is_ascii_digit).count();
        frac = format!("0.{}", &r[..n]).parse().unwrap_or(0.0);
        rest = &r[n..];
    }
    let zone = match rest.trim() {
        "" => None,
        "Z" | "z" => Some(0),
        z => {
            let sign = match z.as_bytes()[0] { b'+' => 1, b'-' => -1, _ => return None };
            let d: String = z[1..].chars().filter(char::is_ascii_digit).collect();
            let (zh, zm) = match d.len() { 2 => (d.parse::<i64>().ok()?, 0), 4 => (d[..2].parse::<i64>().ok()?, d[2..].parse::<i64>().ok()?), _ => return None };
            Some(sign * (zh * 3600 + zm * 60))
        }
    };
    Some(((days(y, mo, d) * 86400 + h * 3600 + mi * 60 + se) as f64 + frac, zone))
}
fn ensure_len(b: &[u8], n: usize) -> Option<()> {
    (b.len() >= n).then_some(())
}
/// Days since 1970-01-01 of a date of the Gregorian calendar (also before it).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
/// Where a track was at a moment: between two points that are no further apart than `gap` seconds, on the line between them; else at the nearer one, if it is
/// within `gap / 2`. None: the track does not say it.
pub fn at(track: &[Point], t: f64, gap: f64) -> Option<[f64; 2]> {
    let i = track.partition_point(|p| p.t <= t);
    let (before, after) = (i.checked_sub(1).map(|k| track[k]), track.get(i).copied());
    match (before, after) {
        (Some(a), Some(b)) if b.t - a.t <= gap => {
            let k = if b.t > a.t { (t - a.t) / (b.t - a.t) } else { 0.0 };
            Some([a.at[0] + (b.at[0] - a.at[0]) * k, a.at[1] + (b.at[1] - a.at[1]) * k])
        }
        (a, b) => [a, b].into_iter().flatten().filter(|p| (p.t - t).abs() <= gap / 2.0).min_by(|p, q| (p.t - t).abs().total_cmp(&(q.t - t).abs())).map(|p| p.at),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moments_as_files_write_them() {
        assert_eq!(moment("1970-01-01T00:00:00Z"), Some((0.0, Some(0))));
        assert_eq!(moment("2026-12-01T10:00:00Z"), Some((1_796_119_200.0, Some(0))));
        assert_eq!(moment("2026-12-01T18:00:00.5+08:00"), Some((1_796_148_000.5, Some(8 * 3600))));
        assert_eq!(moment("2026:12:01 18:00:00"), Some((1_796_148_000.0, None)));
        assert_eq!(moment("2024-02-29T00:00:00-0530"), Some((1_709_164_800.0, Some(-(5 * 3600 + 30 * 60)))));
        for bad in ["", "2026-12-01", "2026-13-01T00:00:00Z", "2026-12-01T00:00:00 hours", "2026/12/01 00:00:00", "２０２６-12-01T00:00:00Z"] {
            assert_eq!(moment(bad), None, "{bad}")
        }
    }
    /// Points of tracks, routes and waypoints that have a time, of 1.1 and of 1.0 with a prefix; those without a time or with no place are not.
    #[test]
    fn a_track_is_read() {
        let f = br#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="a watch" xmlns="http://www.topografix.com/GPX/1/1">
 <wpt lat="48.0" lon="2.0"><name>no time</name></wpt>
 <trk><name>walk</name><trkseg>
  <trkpt lat="48.8584" lon="2.2945"><ele>35</ele><time>2026-12-01T10:00:10Z</time></trkpt>
  <trkpt lat="48.8606" lon="2.3376"><time>2026-12-01T10:00:00Z</time></trkpt>
  <trkpt lat="91" lon="2"><time>2026-12-01T10:00:20Z</time></trkpt>
 </trkseg></trk>
 <rte><rtept lat="-33.8568" lon="151.2153"><time>2026-12-01T21:00:00+11:00</time></rtept></rte>
</gpx>"#;
        let v = read(f).unwrap();
        let t0 = moment("2026-12-01T10:00:00Z").unwrap().0;
        assert_eq!(v, [Point { at: [48.8606, 2.3376], t: t0 }, Point { at: [-33.8568, 151.2153], t: t0 }, Point { at: [48.8584, 2.2945], t: t0 + 10.0 }]);
        let old = br#"<g:gpx xmlns:g="http://www.topografix.com/GPX/1/0"><g:trk><g:trkseg><g:trkpt lat="1" lon="2"><g:time>2026-12-01T10:00:00Z</g:time></g:trkpt></g:trkseg></g:trk></g:gpx>"#;
        assert_eq!(read(old).unwrap().len(), 1);
        assert!(read(b"<kml/>").is_err() && read(b"not xml at all").is_err());
    }
    /// Between two points on the line between them, near one of them that one, far from all of them nowhere.
    #[test]
    fn where_a_track_was() {
        let p = |a: f64, t: f64| Point { at: [a, 10.0], t };
        let track = [p(1.0, 0.0), p(2.0, 100.0), p(5.0, 10_000.0)];
        assert_eq!(at(&track, 50.0, 600.0), Some([1.5, 10.0]));
        assert_eq!(at(&track, 100.0, 600.0), Some([2.0, 10.0]));
        // (a gap of the track: the nearer point, if it is near enough)
        assert_eq!(at(&track, 350.0, 600.0), Some([2.0, 10.0]));
        assert_eq!(at(&track, 9_800.0, 600.0), Some([5.0, 10.0]));
        assert_eq!(at(&track, 5_000.0, 600.0), None);
        assert_eq!((at(&track, -200.0, 600.0), at(&track, -400.0, 600.0), at(&[], 0.0, 600.0)), (Some([1.0, 10.0]), None, None));
    }
}
