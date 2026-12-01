//! Animated GIF, PNG and WebP as clips. The system decodes and puts the pictures together; when each one is shown is read from the file itself.
use super::image::{Facts, Picture, Source};
use super::stills::Pictures;
use super::track::{File, FileId};
use super::{format, image};
use crate::*;
use parking_lot::Mutex;
use pn_image::timing::{Timing, shown, timing};
use std::path::PathBuf;

/// Larger files are not read for their times; they are stills as before.
const MAX_FILE: u64 = 1 << 30;

/// When the pictures of an animation are shown.
pub struct Times {
    /// Beginnings, and the end behind them.
    starts: Vec<Time>,
    pub rate: FrameRate,
    pub vfr: bool,
    pub clear: bool,
    pub plays: u32,
    pub cut: bool,
}
impl Times {
    /// None: the file is one picture.
    pub fn of(path: &Path) -> Result<Option<Times>> {
        if !matches!(file_ext(&path.to_string_lossy()).as_str(), "gif" | "png" | "apng" | "webp") {
            return Ok(None);
        }
        let f = File::open(path)?;
        if f.len > MAX_FILE || !may_move(&f)? {
            return Ok(None);
        }
        let d = f.read(0, f.len as usize)?;
        Ok(timing(d.bytes()).and_then(Times::new))
    }
    fn new(t: Timing) -> Option<Times> {
        let delays: Vec<(u32, u32)> = t.delays.iter().map(|d| shown(*d)).collect();
        // a time of its own for every picture, added up without rounding
        let flicks = |d: &(u32, u32)| (FLICKS as i128 * d.0 as i128, d.1 as i128);
        let (mut starts, mut at) = (vec![Time::ZERO], (0i128, 1i128));
        for d in &delays {
            let (n, k) = flicks(d);
            at = if at.1 == k { (at.0 + n, k) } else { reduced(at.0 * k + n * at.1, at.1 * k) };
            starts.push(Time((at.0 / at.1) as i64));
        }
        let n = delays.len() as i64;
        let total = *starts.last()?;
        // 1 a 100th second, or the 1000th: what the file can say
        let tick = delays.iter().map(|d| Time::from_secs(1.0 / d.1 as f64)).max()?;
        let (rate, vfr) = match even(&delays).or_else(|| usual(&starts, tick)) {
            Some(r) => {
                starts = (0..=n).map(|i| r.from_frame(i)).collect();
                (r, false)
            }
            None => (FrameRate::from_f64(n as f64 / total.secs())?, true),
        };
        Some(Times { starts, rate, vfr, clear: t.clear, plays: t.plays, cut: t.cut })
    }
    pub fn count(&self) -> i64 {
        self.starts.len() as i64 - 1
    }
    pub fn duration(&self) -> Time {
        self.starts[self.starts.len() - 1]
    }
    pub fn at(&self, t: Time) -> i64 {
        (self.starts.partition_point(|s| *s <= t) as i64 - 1).clamp(0, self.count() - 1)
    }
    fn pts(&self, i: i64) -> Time {
        self.starts[i.clamp(0, self.count()) as usize]
    }
    /// What an image file's facts become.
    pub fn stream(&self, x: &Facts) -> VideoStream {
        VideoStream {
            codec: "image".into(),
            profile: format!("{} {}-bit", x.kind, x.bits),
            fourcc: x.kind.clone(),
            width: x.w,
            height: x.h,
            coded_w: x.w,
            coded_h: x.h,
            par: 1.0,
            rate: self.rate,
            vfr: self.vfr,
            frames: self.count(),
            duration: self.duration(),
            bit_depth: x.bits,
            // the system says alpha of every animated PNG
            alpha: self.clear,
            intra_only: true,
            ..Default::default()
        }
    }
}
fn reduced(a: i128, b: i128) -> (i128, i128) {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y)
    }
    let g = x.max(1);
    (a / g, b / g)
}
/// All pictures stand equally long.
fn even(d: &[(u32, u32)]) -> Option<FrameRate> {
    let (n, k) = d[0];
    if n == 0 || d.iter().any(|x| x.0 as u64 * k as u64 != n as u64 * x.1 as u64) {
        return None;
    }
    let (k, n) = reduced(k as i128, n as i128);
    Some(FrameRate::new(i32::try_from(k).ok()?, i32::try_from(n).ok()?))
}
/// A rate whose frames were rounded to the ticks of the file: 30 frames a second are 3, 3 and 4 hundredths in a GIF. Whole rates go first: over a few
/// pictures 24 and 23.976 are the same file.
fn usual(starts: &[Time], tick: Time) -> Option<FrameRate> {
    const WHOLE: [i32; 12] = [24, 25, 30, 60, 50, 12, 15, 20, 10, 8, 6, 48];
    const NTSC: [i32; 3] = [24, 30, 60];
    let whole = WHOLE.map(|n| FrameRate::new(n, 1));
    let ntsc = NTSC.map(|n| FrameRate::new(n * 1000, 1001));
    let far = |r: &FrameRate| starts.iter().enumerate().map(|(i, s)| (*s - r.from_frame(i as i64)).abs()).max().unwrap_or_default();
    let best =
        |list: &[FrameRate], within: Time| list.iter().map(|r| (far(r), *r)).min_by_key(|x| x.0).filter(|x| x.0 <= within).map(|x| x.1);
    // rounded to the nearest; or cut off
    let half = Time(tick.0 / 2 + 2);
    best(&whole, half).or_else(|| best(&ntsc, half)).or_else(|| best(&whole, tick)).or_else(|| best(&ntsc, tick))
}
/// Whether the first bytes allow more than one picture: most pictures do not, and need not be read for it.
fn may_move(f: &File) -> Result<bool> {
    let head = f.read(0, f.len.min(64) as usize)?;
    let d = head.bytes();
    if d.starts_with(b"GIF8") {
        return Ok(true);
    }
    if d.len() >= 21 && d.starts_with(b"RIFF") && &d[8..12] == b"WEBP" {
        return Ok(&d[12..16] == b"VP8X" && d[20] & 2 != 0);
    }
    if !d.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(false);
    }
    // it is said before the first picture
    let mut at = 8u64;
    for _ in 0..1000 {
        if at + 8 > f.len {
            return Ok(false);
        }
        let h = f.read(at, 8)?;
        let h = h.bytes();
        match &h[4..8] {
            b"acTL" => return Ok(true),
            b"IDAT" | b"IEND" => return Ok(false),
            _ => at += 12 + u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64,
        }
    }
    Ok(false)
}

/// The file's decoder. Pictures are made of the ones before them, so there is one, and it is asked by one at a time.
struct Held(Source);
// SAFETY: image sources are reference counted atomically; this one is only used under the lock of `Moving`.
unsafe impl Send for Held {}
pub struct Moving {
    path: PathBuf,
    file: FileId,
    times: Times,
    info: VideoStream,
    held: Mutex<Option<Held>>,
}
impl Moving {
    pub fn new(path: &Path, times: Times) -> Result<Moving> {
        let info = times.stream(&image::facts(path)?);
        Ok(Moving { path: path.into(), file: FileId::of_alone(path)?, times, info, held: Mutex::default() })
    }
    fn picture(&self, i: i64) -> Result<Picture> {
        let mut g = self.held.lock();
        if FileId::of_alone(&self.path)? != self.file {
            bail!(MediaError::new(Fault::Unreadable, format!("{} was exchanged or changed since it was opened", self.path.display())));
        }
        let s = match &*g {
            Some(s) => s,
            None => g.insert(Held(Source::open(&self.path)?)),
        };
        let p = s.0.picture(i as usize)?;
        ensure!(
            (p.w, p.h) == (self.info.width, self.info.height),
            "picture {i} is {} x {}, the animation {} x {}",
            p.w,
            p.h,
            self.info.width,
            self.info.height
        );
        Ok(p)
    }
}
impl Pictures for Moving {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn count(&self) -> i64 {
        self.times.count()
    }
    fn at(&self, t: Time) -> i64 {
        self.times.at(t)
    }
    fn pts(&self, i: i64) -> Time {
        self.times.pts(i)
    }
    fn unchanged(&self) -> Result<()> {
        ensure!(FileId::of_alone(&self.path)? == self.file, "{} was exchanged or changed since it was opened", self.path.display());
        Ok(())
    }
    fn decode(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        let p = self.picture(i).with_context(|| format!("picture {i} of {}", self.path.display()))?;
        let pb = p.buffer()?;
        let planes = format::planes(&pb)?;
        let crop = [0., 0., pb.width() as f32, pb.height() as f32];
        let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
        let (pts, dur) = (self.times.pts(i), self.times.pts(i + 1) - self.times.pts(i));
        Ok((VideoFrame { index: i, pts, dur, crop, layout: Layout::Rgba, color, planes, pb, concealed: false }, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(delays: &[(u32, u32)]) -> Times {
        Times::new(Timing { delays: delays.to_vec(), ..Default::default() }).unwrap()
    }
    #[test]
    fn rates_are_found_behind_rounded_times() {
        // equal times are a rate, whatever it is
        for (d, r) in
            [((4, 100), (25, 1)), ((3, 100), (100, 3)), ((1001, 30000), (30000, 1001)), ((40, 1000), (25, 1)), ((0, 100), (10, 1))]
        {
            let t = of(&[d; 7]);
            assert_eq!((t.rate, t.vfr, t.count()), (FrameRate::new(r.0, r.1), false, 7), "{d:?}");
            assert_eq!(t.duration(), t.rate.from_frame(7));
        }
        // rounded to hundredths, and to thousandths
        for (num, den) in [(24000, 1001), (24, 1), (30000, 1001), (30, 1), (15, 1), (12, 1), (60, 1)] {
            for tick in [100i64, 1000] {
                if tick == 100 && num / den >= 60 {
                    continue;
                }
                let at = |i: i64| (i * den as i64 * tick + num as i64 / 2) / num as i64;
                let t = of(&(0..90).map(|i| ((at(i + 1) - at(i)) as u32, tick as u32)).collect::<Vec<_>>());
                assert_eq!((t.rate, t.vfr), (FrameRate::new(num, den), false), "{num}/{den} at {tick}");
                assert!((0..90).all(|i| t.at(t.rate.from_frame(i)) == i && t.at(t.rate.from_frame(i + 1) - Time(1)) == i));
            }
        }
        // its own time for every picture
        let t = of(&[(10, 100), (50, 100), (5, 100), (200, 100)]);
        assert!(t.vfr && t.count() == 4 && t.duration() == Time::from_secs(2.65));
        let at = |s: f64| t.at(Time::from_secs(s));
        assert_eq!([at(0.0), at(0.099), at(0.1), at(0.599), at(0.6), at(0.65), at(2.6), at(99.0)], [0, 0, 1, 1, 2, 3, 3, 3]);
    }
}
