//! What a drone wrote of its flight beside the recording (DJI: the subtitles of the video, `.SRT`): how high it was, how fast and where.
use pn_base::*;
use std::path::{Path, PathBuf};

/// A flight, five times a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flight {
    /// Above the place where it took off, metres. Empty: it does not say.
    pub height: Vec<f32>,
    /// Over the ground, metres a second. Empty: it does not say where it was.
    pub speed: Vec<f32>,
    /// What it flew since the recording began, metres.
    pub way: Vec<f32>,
    /// East and north of where it was then, metres.
    pub place: Vec<[f32; 2]>,
}
/// How often.
pub const RATE: f64 = 5.0;
/// Nothing larger is read: some hours of it have ten megabytes each.
const LARGEST: u64 = 128 << 20;
/// What stands still in the air drifts a little, metres a second.
const STILL: f64 = 0.4;

/// The file beside a recording, if there is one.
pub fn beside(path: &Path) -> Option<PathBuf> {
    ["SRT", "srt"].iter().map(|e| path.with_extension(e)).find(|f| f.is_file())
}
/// The flight of a recording.
pub fn of(path: &Path) -> Option<Flight> {
    read(&String::from_utf8_lossy(&pn_base::bounded::read(&beside(path)?, LARGEST).ok()?))
}
impl Flight {
    /// One of its values at a time of the recording, seconds.
    pub fn at<const N: usize>(v: &[[f32; N]], t: f64) -> Option<[f32; N]> {
        let x = (t * RATE).clamp(0.0, v.len().checked_sub(1)? as f64);
        let (a, k) = (v[x as usize], x.fract() as f32);
        let b = v[(x as usize + 1).min(v.len() - 1)];
        Some(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k))
    }
    pub fn value(v: &[f32], t: f64) -> Option<f32> {
        let x = (t * RATE).clamp(0.0, v.len().checked_sub(1)? as f64);
        let (a, k) = (v[x as usize], x.fract() as f32);
        Some(a + (v[(x as usize + 1).min(v.len() - 1)] - a) * k)
    }
}
/// What one of the subtitles says.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
struct Said {
    t: f64,
    height: Option<f64>,
    /// Latitude and longitude, degrees.
    place: Option<[f64; 2]>,
}
/// "00:01:02,345", seconds.
fn time(s: &str) -> Option<f64> {
    let mut v = 0.0;
    for p in s.trim().split(':') {
        v = v * 60.0 + p.replace(',', ".").parse::<f64>().ok().filter(|x| (0.0..1e6).contains(x))?
    }
    Some(v)
}
/// The number after a word and what separates them: "rel_alt: 1.2", "latitude : 22.1", "H 3.5m".
fn after(s: &str, word: &str) -> Option<f64> {
    let mut from = 0;
    while let Some(i) = s[from..].find(word).map(|i| i + from) {
        from = i + word.len();
        // (a word of its own: "altitude" is not in "latitude", but "alt" is in "rel_alt")
        if s[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let rest = s[from..].trim_start_matches([' ', ':']);
        if rest.len() == s.len() - from {
            continue;
        }
        let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(rest.len());
        if let Ok(x) = rest[..end].parse::<f64>() && x.is_finite() {
            return Some(x);
        }
    }
    None
}
fn said(cue: &str, t: f64) -> Said {
    let height = after(cue, "rel_alt").or_else(|| after(cue, "H")).or_else(|| after(cue, "BAROMETER"));
    let place = match (after(cue, "latitude"), after(cue, "longitude").or_else(|| after(cue, "longtitude"))) {
        (Some(a), Some(o)) => Some([a, o]),
        // "GPS(113.9, 22.1, 17)": longitude first
        _ => cue.split_once("GPS").and_then(|(_, r)| r.trim_start().strip_prefix('(')).and_then(|r| {
            let mut v = r.split(')').next()?.split(',').map(|x| x.trim().parse::<f64>().ok());
            let (o, a) = (v.next()??, v.next()??);
            Some([a, o])
        }),
    };
    // (0, 0 is what it says before it knows)
    let place = place.filter(|p| p[0].abs() <= 90.0 && p[1].abs() <= 180.0 && (p[0].abs() > 1e-6 || p[1].abs() > 1e-6));
    Said { t, height: height.filter(|h| h.abs() < 20_000.0), place }
}
/// Its height where it says only that of the sea: above where the recording began.
fn sea(cue: &str) -> Option<f64> {
    after(cue, "abs_alt").or_else(|| after(cue, "altitude")).filter(|h| h.abs() < 20_000.0)
}
/// What the subtitles of a recording say of its flight; None if they are subtitles of something else.
pub fn read(text: &str) -> Option<Flight> {
    let mut all: Vec<Said> = vec![];
    let mut high: Vec<Option<f64>> = vec![];
    let mut now: Option<(f64, String)> = None;
    let mut end = |x: &mut Option<(f64, String)>| {
        if let Some((t, s)) = x.take() && all.last().is_none_or(|l| t > l.t) {
            all.push(said(&s, t));
            high.push(sea(&s))
        }
    };
    for l in text.lines() {
        match l.split_once("-->").and_then(|(a, _)| time(a)) {
            Some(t) => {
                end(&mut now);
                now = Some((t, String::new()))
            }
            // (no subtitle of these has more than some lines)
            None => {
                if let Some((_, s)) = now.as_mut() && s.len() < 4000 {
                    s.push_str(l);
                    s.push(' ')
                }
            }
        }
    }
    end(&mut now);
    let cues = all.len();
    let most = |n: usize| n * 10 >= cues * 8 && n >= 5;
    if !all.iter().any(|s| s.height.is_some()) && let Some(first) = high.iter().flatten().next().copied() {
        all.iter_mut().zip(&high).for_each(|(s, h)| s.height = h.map(|h| h - first))
    }
    let (heights, places) = (all.iter().filter(|s| s.height.is_some()).count(), all.iter().filter(|s| s.place.is_some()).count());
    // subtitles of a camera that does not fly say nothing of this
    if !most(heights) && !most(places) {
        return None;
    }
    let n = ((all.last()?.t * RATE).ceil() as usize + 1).min(40 * 3600 * RATE as usize);
    let mut f = Flight::default();
    if most(heights) {
        let v: Vec<(f64, [f64; 2])> = all.iter().filter_map(|s| Some((s.t, [s.height?, 0.0]))).collect();
        f.height = fitted(&v, n, 0.15).iter().map(|x| x.0[0] as f32).collect()
    }
    if most(places) {
        let o = all.iter().find_map(|s| s.place)?;
        let r = 6_371_008.8f64.to_radians();
        let k = o[0].to_radians().cos();
        let east = |d: f64| if d > 180.0 { d - 360.0 } else if d < -180.0 { d + 360.0 } else { d };
        let v: Vec<(f64, [f64; 2])> = all.iter().filter_map(|s| s.place.map(|p| (s.t, [east(p[1] - o[1]) * r * k, (p[0] - o[0]) * r]))).collect();
        let mut way = 0.0;
        for (p, d) in fitted(&v, n, 0.75) {
            let fast = d[0].hypot(d[1]);
            f.way.push(way as f32);
            way += if fast > STILL { fast / RATE } else { 0.0 };
            f.speed.push(if fast > STILL { fast as f32 } else { 0.0 });
            f.place.push(p.map(|x| x as f32))
        }
    }
    Some(f)
}
/// Values and how they change, at every moment: of the straight line that fits what was said within `around` seconds of it best.
fn fitted(v: &[(f64, [f64; 2])], n: usize, around: f64) -> Vec<([f64; 2], [f64; 2])> {
    let (mut from, mut to) = (0, 0);
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE;
            while from + 1 < v.len() && v[from].0 < t - around {
                from += 1
            }
            while to < v.len() && v[to].0 <= t + around {
                to += 1
            }
            // (where nothing was said: what was said last)
            let w = if from < to { &v[from..to] } else { &v[from.min(v.len() - 1)..from.min(v.len() - 1) + 1] };
            let m = w.iter().map(|x| x.0 - t).sum::<f64>() / w.len() as f64;
            let s = w.iter().map(|x| (x.0 - t - m).powi(2)).sum::<f64>();
            let line = |k: usize| {
                let mean = w.iter().map(|x| x.1[k]).sum::<f64>() / w.len() as f64;
                let d = if s > 1e-9 { w.iter().map(|x| (x.0 - t - m) * (x.1[k] - mean)).sum::<f64>() / s } else { 0.0 };
                // (no further than what was said)
                (mean - d * m.clamp(-around, around), d)
            };
            let (a, b) = (line(0), line(1));
            ([a.0, b.0], [a.1, b.1])
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cue(i: usize, rate: f64, what: &str) -> String {
        let t = |x: f64| format!("{:02}:{:02}:{:02},{:03}", (x / 3600.0) as u32, (x / 60.0) as u32 % 60, x as u32 % 60, (x.fract() * 1000.0) as u32);
        let (a, b) = (i as f64 / rate, (i + 1) as f64 / rate);
        format!("{}\n{} --> {}\n<font size=\"28\">FrameCnt: {}, DiffTime: 33ms\n2026-09-03 08:06:00.000\n{what}</font>\n\n", i + 1, t(a), t(b), i + 1)
    }
    /// A circle of 50 m at 10 m/s, rising 2 m a second, in the words of one of the drones.
    fn circle(words: impl Fn(f64, f64, f64) -> String) -> Flight {
        let text: String = (0..900)
            .map(|i| {
                let t = i as f64 / 30.0;
                let (x, y) = (50.0 * (t * 0.2).sin(), 50.0 * (1.0 - (t * 0.2).cos()));
                let k = 111_194.93f64;
                // (it says where it is ten times a second, and a millionth of a degree is all it knows)
                cue(i, 30.0, &words(40.0 + y / k, 10.0 + x / (k * 40f64.to_radians().cos()), 2.0 * t))
            })
            .collect();
        read(&text).unwrap()
    }
    fn is_circle(f: &Flight) {
        assert_eq!(f.height.len(), 151);
        for i in [3usize, 50, 100, 145] {
            assert!((f.height[i] - i as f32 * 0.4).abs() < 0.15, "{i}: {}", f.height[i]);
            assert!((f.speed[i] - 10.0).abs() < 0.4, "{i}: {}", f.speed[i]);
            assert!((f.way[i] - i as f32 * 2.0).abs() < 4.0, "{i}: {}", f.way[i]);
        }
        let p = Flight::at(&f.place, 5.0 * std::f64::consts::PI).unwrap();
        assert!(p[0].abs() < 1.0 && (p[1] - 100.0).abs() < 1.5, "{p:?}");
    }
    #[test]
    fn a_flight_is_read_in_the_words_of_every_drone() {
        is_circle(&circle(|a, o, h| format!("[iso: 100] [shutter: 1/59.9] [fnum: 4.0] [ev: 0] [latitude: {a:.6}] [longitude: {o:.6}] [rel_alt: {h:.3} abs_alt: {:.3}] [ct: 5600]", h + 1604.0)));
        is_circle(&circle(|a, o, h| format!("[iso : 110] [shutter : 1/200.0] [latitude : {a:.6}] [longtitude : {o:.6}] [altitude: {:.6}]", h + 91.0)));
        is_circle(&circle(|a, o, h| format!("F/2.8, SS 206.14, ISO 150, EV 0, GPS ({o:.6}, {a:.6}, 15), D 18.09m, H {h:.2}m, H.S 5.20m/s, V.S 2.00m/s")));
    }
    #[test]
    fn what_stands_in_the_air_does_not_fly() {
        let text: String = (0..300).map(|i| cue(i, 30.0, &format!("[latitude: {:.6}] [longitude: 10.000000] [rel_alt: 30.0 abs_alt: 31.0]", 40.0 + (i % 3) as f64 * 1e-6))).collect();
        let f = read(&text).unwrap();
        assert!(f.speed.iter().all(|s| *s == 0.0) && f.way.iter().all(|s| *s == 0.0), "{:?}", f.speed);
    }
    #[test]
    fn other_subtitles_are_no_flight() {
        assert_eq!(read("1\n00:00:01,000 --> 00:00:02,000\nHello [laughs], the altitude: high\n\n2\n00:00:02,500 --> 00:00:03,000\nH 12\n"), None);
        assert_eq!(read(""), None);
        assert_eq!(read("--> --> -->\n99:99 --> x\n\u{feff}"), None);
        // a camera that does not fly, and one that does not know where it is
        let pocket: String = (0..60).map(|i| cue(i, 30.0, "[iso: 100] [shutter: 1/59.9] [fnum: 2.0]")).collect();
        assert_eq!(read(&pocket), None);
        let lost: String = (0..60).map(|i| cue(i, 30.0, "[latitude: 0.000000] [longitude: 0.000000] [rel_alt: 1.200 abs_alt: 1.0]")).collect();
        let f = read(&lost).unwrap();
        assert!(f.speed.is_empty() && f.place.is_empty() && (f.height[3] - 1.2).abs() < 1e-3);
    }
}
