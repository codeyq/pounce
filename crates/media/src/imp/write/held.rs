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
