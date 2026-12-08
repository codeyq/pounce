//! What a movie holds of the constant rate that was asked for. MP4 and MOV have no stuffing (ISO/IEC 14496-15: a stored stream has no filler data), so a
//! passage that needs less takes less; a constant rate is there the cap that the encoder is held to, and what came of it is read from the file.
use pn_base::*;
use std::path::Path;

/// How far an encoder may be ahead of a constant rate, seconds: the buffer that it is told.
pub const AHEAD: f64 = 0.5;
/// Megabits a second of the pictures of a file, in the order in which they are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Held {
    pub asked: f64,
    pub mean: f64,
    /// The least and the most of any whole second.
    pub least: f64,
    pub most: f64,
    /// Seconds of the rate that it was ahead of it at most, as a buffer that is read at the rate sees it.
    pub ahead: f64,
}
impl Held {
    /// Nothing took more than the rate and its buffer.
    pub fn kept(&self) -> bool {
        self.ahead <= AHEAD * 1.05
    }
}
/// Holds an encoder to a constant rate. One that goes over what it is asked for does so in proportion (measured, macOS 27: H.264 by a third at a tenth of a bit a pixel): so much less is asked of
/// it, and less still as it is ahead of the rate, counting what is inside of it on the way.
pub struct Rein {
    bits: f64,
    each: f64,
    buffer: f64,
    over: f64,
    /// The share of the rate that is asked for, and that was when each picture inside of the encoder was given to it.
    asked: f64,
    inside: std::collections::VecDeque<f64>,
    /// What came out and is not counted yet: what is asked for with a picture goes by those up to `INSIDE` before it, however soon the others came.
    came: std::collections::VecDeque<f64>,
    /// What comes out for what was asked for.
    makes: f64,
}
/// How much less is asked for when the buffer is full; at least so much of the rate is asked for; how fast it learns what the encoder makes, and the most that it believes.
/// (Measured on the encoder of an M4 Pro, macOS 27: of seven settings these kept 2 and 10 Mb/s of noise, gradients and zone plates closest.)
const PULL: f64 = 1.5;
const LEAST: f64 = 0.1;
const LEARNS: f64 = 0.01;
const MAKES: f64 = 2.0;
/// Pictures that such an encoder has inside at once: it hears of what it made soon.
pub const INSIDE: usize = 5;
impl Rein {
    /// `bits` a second, pictures a second, seconds of the buffer.
    pub fn new(bits: f64, fps: f64, buffer: f64) -> Rein {
        Rein { bits, each: bits / fps.max(1e-3), buffer, over: 0.0, asked: 1.0, inside: Default::default(), came: Default::default(), makes: 1.0 }
    }
    /// A picture came out of the encoder, of so many bits.
    pub fn came(&mut self, bits: f64) {
        self.came.push_back(bits)
    }
    fn count(&mut self, bits: f64) {
        self.over = (self.over + bits - self.each).max(0.0);
        let share = self.inside.pop_front().unwrap_or(self.asked);
        self.makes = (self.makes + LEARNS * (bits / (share * self.each) - self.makes)).clamp(1.0, MAKES)
    }
    /// A picture is about to be given to it. What is asked for from it on; None: what was asked for before.
    pub fn ask(&mut self) -> Option<i64> {
        while let Some(x) = self.came.front().copied().filter(|_| self.inside.len() >= INSIDE) {
            self.came.pop_front();
            self.count(x)
        }
        // where it will be when what is inside has come out
        let over = self.inside.iter().fold(self.over, |o, share| (o + (share * self.makes - 1.0) * self.each).max(0.0));
        let share = ((1.0 - PULL * over / (self.bits * self.buffer).max(1.0)) / self.makes).clamp(LEAST, 1.0);
        let other = (share - self.asked).abs() >= 0.02 || share == 1.0 && self.asked < 1.0;
        if other {
            self.asked = share
        }
        self.inside.push_back(self.asked);
        other.then(|| (self.bits * share).round() as i64)
    }
}
/// Of the first picture track of a movie.
pub fn held(path: &Path, bits: u64, rate: FrameRate) -> Result<Held> {
    let c = pn_demux::open(path)?;
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).context("no pictures")?;
    of(t.samples.iter().map(|s| s.size as u64), bits, rate.fps()).context("no pictures")
}
fn of(sizes: impl Iterator<Item = u64>, bits: u64, fps: f64) -> Option<Held> {
    let b: Vec<f64> = sizes.map(|s| s as f64 * 8.0).collect();
    if b.is_empty() || bits == 0 || fps <= 0.0 {
        return None;
    }
    let (rate, each) = (bits as f64, bits as f64 / fps);
    let (mut over, mut ahead) = (0f64, 0f64);
    for x in &b {
        // (what was not used is gone: a buffer that is full takes no more in)
        over = (over + x - each).max(0.0);
        ahead = ahead.max(over);
    }
    let n = (fps.round() as usize).clamp(1, b.len());
    // whole seconds; a movie that is shorter is one
    let seconds: Vec<f64> = b.chunks_exact(n).map(|c| c.iter().sum::<f64>() * fps / n as f64 / 1e6).collect();
    Some(Held {
        asked: rate / 1e6,
        mean: b.iter().sum::<f64>() * fps / b.len() as f64 / 1e6,
        least: seconds.iter().copied().fold(f64::INFINITY, f64::min),
        most: seconds.iter().copied().fold(0.0, f64::max),
        ahead: ahead / rate,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// An encoder that makes a third more than it is asked for, and hears of it five pictures later, is held to the rate and its buffer; one that keeps the rate is asked for nothing else.
    #[test]
    fn an_encoder_that_goes_over_is_reined_in() {
        for (more, first) in [(1.36, 1.0), (1.36, 6.0), (1.1, 1.0), (1.0, 1.0)] {
            let (bits, fps) = (2e6, 25.0);
            let film = |held: bool| {
                let mut r = Rein::new(bits, fps, AHEAD);
                let (mut ask, mut way, mut out, mut said) = (bits, std::collections::VecDeque::new(), vec![], 0);
                for n in 0..400 {
                    if let Some(a) = r.ask().filter(|_| held) {
                        ask = a as f64;
                        said += 1
                    }
                    way.push_back(ask / fps * more * if n == 0 { first } else { 1.0 });
                    if way.len() > INSIDE {
                        let x: f64 = way.pop_front().unwrap();
                        r.came(x);
                        out.push((x / 8.0) as u64)
                    }
                }
                (of(out.into_iter(), bits as u64, fps).unwrap(), said)
            };
            let ((bare, _), (held, said)) = (film(false), film(true));
            assert!(held.kept(), "{more} {first}: {held:?}, by itself {bare:?}");
            assert_eq!((said > 0, bare.kept()), (more > 1.0, more == 1.0), "{more} {first}: {said}");
            // and it is not held below the rate
            assert!(held.mean > 0.93 * 2.0, "{held:?}");
        }
    }
    const K: u64 = 1000;
    /// Seconds of 25 pictures of one size each, KB: what is asked is 8 Mb/s, 40 KB a picture.
    fn film(seconds: &[u64]) -> Held {
        of(seconds.iter().flat_map(|s| std::iter::repeat_n(*s * K, 25)), 8_000_000, 25.0).unwrap()
    }
    #[test]
    fn what_takes_less_is_seen_and_what_takes_more_too() {
        let h = film(&[40, 40, 4, 40]);
        assert!((h.asked - 8.0).abs() < 1e-9 && (h.least - 0.8).abs() < 1e-9 && (h.most - 8.0).abs() < 1e-9 && (h.mean - 6.2).abs() < 1e-9, "{h:?}");
        assert!(h.kept() && h.ahead == 0.0, "{h:?}");
        // half a second over it, in a burst: that is the buffer; a little more is not
        let h = film(&[40, 60, 4]);
        assert!((h.ahead - 0.5).abs() < 1e-9 && h.kept(), "{h:?}");
        let h = film(&[40, 64, 4]);
        assert!((h.ahead - 0.6).abs() < 1e-9 && !h.kept(), "{h:?}");
        // what was saved in a flat second is no credit for the next one
        let h = film(&[4, 64, 40]);
        assert!((h.ahead - 0.6).abs() < 1e-9 && !h.kept(), "{h:?}");
        // a large key frame is paid back by the pictures behind it
        let h = of((0..100).map(|k| if k % 25 == 0 { 200 * K } else { 33 * K }), 8_000_000, 25.0).unwrap();
        assert!((h.ahead - 160.0 / 1000.0).abs() < 1e-9 && h.kept(), "{h:?}");
        // shorter than a second, and nothing
        let h = of([40 * K; 5].into_iter(), 8_000_000, 25.0).unwrap();
        assert!((h.least - 8.0).abs() < 1e-9 && (h.most - 8.0).abs() < 1e-9, "{h:?}");
        assert!(of(std::iter::empty(), 8_000_000, 25.0).is_none() && of([1].into_iter(), 0, 25.0).is_none());
    }
    /// Files of other programs: one whose encoder was held to half a second keeps the cap and takes less in its still seconds; one whose encoder was not held
    /// is told. H.264 and H.265, MP4 and MOV, with pictures that are read in another order than they are shown.
    #[test]
    fn the_cap_of_a_file_is_read_from_it() {
        let dir = std::env::temp_dir().join(format!("pn-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        const BITS: u64 = 1_500_000;
        // noise, two seconds of grey, noise
        let noise = "testsrc2=size=320x180:rate=25,noise=alls=60:allf=t,trim=duration=3";
        let filter = format!("{noise}[a];color=gray:size=320x180:rate=25,trim=duration=2[b];{noise}[c];[a][b][c]concat=n=3");
        for (name, how, capped) in [
            ("a.mp4", "-c:v libx264 -preset ultrafast -bf 2 -g 50 -pix_fmt yuv420p -b:v 1400k -maxrate 1400k -bufsize 350k", true),
            ("b.mov", "-c:v libx265 -preset ultrafast -pix_fmt yuv420p -x265-params bitrate=1400:vbv-maxrate=1400:vbv-bufsize=350:keyint=50:bframes=2:open-gop=0:log-level=error", true),
            ("c.mp4", "-c:v libx264 -preset ultrafast -bf 2 -g 50 -pix_fmt yuv420p -crf 10", false),
        ] {
            let f = dir.join(name);
            let mut c = std::process::Command::new("ffmpeg");
            c.args(["-v", "error", "-y", "-filter_complex", &filter, "-threads", "4"]).args(how.split_whitespace()).arg(&f);
            if !c.status().is_ok_and(|s| s.success()) {
                return skips::missing("ffmpeg");
            }
            let h = held(&f, BITS, FrameRate::new(25, 1)).unwrap();
            println!("{name}: {h:?}");
            assert_eq!(h.kept(), capped, "{name}: {h:?}");
            if capped {
                assert!(h.most < h.asked * 1.5 && h.least < h.asked * 0.4 && h.mean < h.asked, "{name}: {h:?}");
            } else {
                assert!(h.most > h.asked * 1.5, "{name}: {h:?}");
            }
        }
        std::fs::write(dir.join("n.mp4"), b"nothing").unwrap();
        assert!(held(&dir.join("n.mp4"), BITS, FrameRate::new(25, 1)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
