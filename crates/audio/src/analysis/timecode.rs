//! What the time code in the sound of a recording says (`crate::ltc`): its rate, the label of its first sample, where it could not be read and where
//! it jumps.
use crate::ltc::{Found, Reader, per_day};
use pn_base::FrameRate;
use pn_media::AudioAsset;

/// Words read from one channel of an asset between two of its frames, in order; `at` counts from the asset's frame 0.
pub fn read(a: &dyn AudioAsset, channel: u32, from: i64, to: i64, stop: &dyn Fn() -> bool) -> Vec<Found> {
    let ch = a.channels().max(1) as usize;
    let c = (channel as usize).min(ch - 1);
    let mut r = Reader::new(a.sample_rate());
    let (mut out, mut at) = (vec![], from.max(0));
    let to = to.min(a.frames());
    let (mut buf, mut one) = (vec![0f32; 8192 * ch], vec![0f32; 8192]);
    while at < to && !stop() {
        let n = (to - at).min(8192) as usize;
        a.read(at, &mut buf[..n * ch]);
        for (k, v) in one[..n].iter_mut().enumerate() {
            *v = buf[k * ch + c]
        }
        r.push(&one[..n], &mut |f: Found| out.push(Found { at: f.at + from.max(0) as f64, ..f }));
        at += n as i64;
    }
    out
}

/// A stretch where no word could be read, while the code went on (its words are counted), or where none was at all (at the ends).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    pub from: f64,
    pub to: f64,
    /// Words that were not read.
    pub words: i64,
}
/// Where the code jumps: the frame that would have come, and the one that came.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub at: f64,
    pub expected: i64,
    pub found: i64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Words that were read.
    pub words: usize,
    /// Of the words.
    pub rate: FrameRate,
    pub drop: bool,
    /// What decided the rate: "drop frame", "the picture", "measured", "counted"; "assumed": the words run too fast or too slow to tell 24 from
    /// 23.976 or 30 from 29.97 by the clock, and nothing else tells it.
    pub by: &'static str,
    pub backwards: bool,
    /// Words a second over the rate.
    pub speed: f64,
    /// The frame of the words, from midnight, that the code says at the asset's frame 0, with its fraction.
    pub start: f64,
    /// The first word: its frame and where it begins.
    pub first: (i64, f64),
    pub gaps: Vec<Gap>,
    pub jumps: Vec<Jump>,
}

/// What words say together. `picture`: the rate of the pictures beside them, which tells 24 from 23.976 and 30 from 29.97 where it is of the same count;
/// `span`: the frames of the sound that were read. None when no word was read.
pub fn understand(found: &[Found], sample_rate: f64, picture: Option<FrameRate>, span: (f64, f64)) -> Option<Reading> {
    let back = found.iter().filter(|f| f.backwards).count() * 2 > found.len();
    let words: Vec<&Found> = found.iter().filter(|f| f.backwards == back).collect();
    if words.is_empty() {
        return None;
    }
    let mut bits: Vec<f64> = words.iter().map(|f| f.bit).collect();
    bits.sort_by(f64::total_cmp);
    let bit = bits[bits.len() / 2];
    let measured = sample_rate / (80.0 * bit);
    // how many frames a second counts: the frame before a new second, else the highest one, else the speed
    let drop = words.iter().filter(|f| f.word.drop).count() * 2 > words.len();
    let mut counted = None;
    for w in words.windows(2) {
        let (a, b) = if back { (w[1].word, w[0].word) } else { (w[0].word, w[1].word) };
        let next = (w[1].at - w[0].at).abs() < 120.0 * bit;
        if next && b.frames == 0 && a.frames >= 23 && (b.seconds == (a.seconds + 1) % 60) && !drop {
            counted = Some(a.frames as i64 + 1);
        }
    }
    let highest = words.iter().map(|f| f.word.frames as i64).max().unwrap_or(0);
    let (nominal, mut by) = match (drop, counted) {
        (true, _) => (30, "drop frame"),
        (_, Some(n)) if [24, 25, 30].contains(&n) => (n, "counted"),
        _ if highest >= 25 => (30, "counted"),
        _ if highest == 24 => (25, "counted"),
        _ => (
            *[24i64, 25, 30].iter().min_by(|a, b| (**a as f64 - measured).abs().total_cmp(&(**b as f64 - measured).abs())).unwrap(),
            "measured",
        ),
    };
    let family = picture.filter(|p| p.nominal() == nominal || p.nominal() == 2 * nominal);
    let rate = match (drop, family) {
        (true, _) => FrameRate::new(30000, 1001),
        _ if nominal == 25 => FrameRate::new(25, 1),
        (_, Some(p)) => {
            by = if by == "counted" { "the picture" } else { by };
            if p.is_ntsc() { FrameRate::new(nominal as i32 * 1000, 1001) } else { FrameRate::new(nominal as i32, 1) }
        }
        _ => {
            // a clock of its own is right within 100 ppm (§ 9.4); 1000 ppm lie between the two
            let ntsc = FrameRate::new(nominal as i32 * 1000, 1001);
            match ((measured / ntsc.fps() - 1.0).abs() < 4e-4, (measured / nominal as f64 - 1.0).abs() < 4e-4) {
                (true, _) => {
                    by = "measured";
                    ntsc
                }
                (_, true) => {
                    by = "measured";
                    FrameRate::new(nominal as i32, 1)
                }
                _ => {
                    by = "assumed";
                    FrameRate::new(nominal as i32, 1)
                }
            }
        }
    };
    let day = per_day(rate, drop);
    let frame = |f: &Found| f.word.frame(rate);
    let per = 80.0 * bit;
    // runs of words that go on as the code does, each with its first frame and its words (counted from it, and where they begin)
    let (mut gaps, mut jumps) = (vec![], vec![]);
    let mut runs: Vec<(i64, Vec<(f64, f64)>)> = vec![];
    let mut last: Option<(i64, f64)> = None;
    for f in &words {
        let Some(n) = frame(f) else { continue };
        match last {
            Some((pn, pa)) => {
                let k = ((f.at - pa) / per).round() as i64;
                if k < 1 {
                    continue;
                }
                let step = if back { (pn - n).rem_euclid(day) } else { (n - pn).rem_euclid(day) };
                if step != k {
                    jumps.push(Jump {
                        at: f.at - if back { per } else { 0.0 },
                        expected: if back { pn - k } else { pn + k }.rem_euclid(day),
                        found: n,
                    });
                    runs.push((n, vec![]));
                } else if k > 1 {
                    gaps.push(Gap { from: pa + if back { 0.0 } else { per }, to: f.at - if back { per } else { 0.0 }, words: k - 1 });
                }
            }
            None => runs.push((n, vec![])),
        }
        let (f0, pts) = runs.last_mut()?;
        let k = if back { (*f0 - n).rem_euclid(day) } else { (n - *f0).rem_euclid(day) };
        pts.push((k as f64, f.at));
        last = Some((n, f.at));
    }
    let (f0, pts) = runs.first()?;
    let (f0, a0) = (*f0, pts.first()?.1);
    let m = pts.len() as f64;
    let (sx, sy) = pts.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    let (mx, my) = (sx / m, sy / m);
    let (sxx, sxy) = pts.iter().fold((0.0, 0.0), |s, p| (s.0 + (p.0 - mx).powi(2), s.1 + (p.0 - mx) * (p.1 - my)));
    let slope = if sxx > 0.0 { sxy / sxx } else { per };
    let at0 = my - slope * mx;
    let start = if back { f0 as f64 + at0 / slope } else { f0 as f64 - at0 / slope };
    if let (Some(a), Some(z)) = (words.first(), words.last()) {
        let (head, tail) = if back { (a.at - per, z.at) } else { (a.at, z.at + per) };
        if head - span.0 > 1.5 * per {
            gaps.insert(0, Gap { from: span.0, to: head, words: ((head - span.0) / slope).floor() as i64 });
        }
        if span.1 - tail > 1.5 * per {
            gaps.push(Gap { from: tail, to: span.1, words: ((span.1 - tail) / slope).floor() as i64 });
        }
    }
    Some(Reading {
        words: words.len(),
        rate,
        drop,
        by,
        backwards: back,
        speed: sample_rate / slope / rate.fps(),
        start,
        first: (f0, a0),
        gaps,
        jumps,
    })
}
