//! What a multicam clip hears of its angle: the first track that was recorded (as the multicam timeline has it), another one, or every channel of all
//! of them. The timeline inside is played with its recordings read that way, so that retiming, reversing and cuts are those of every nested timeline.
use pn_media::{AudioAsset, Damage};
use pn_model::{ALL_STREAMS, ChannelFormat, Clip, ClipKind, MediaItem, Project, Sequence};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// What the clips inside say.
    Own,
    /// One further track.
    One(u32),
    /// Every channel of all tracks, in their order.
    All,
}
impl Recorded {
    pub fn of(c: &Clip) -> Recorded {
        match c.stream {
            0 => Recorded::Own,
            ALL_STREAMS => Recorded::All,
            k => Recorded::One(k),
        }
    }
}
/// Channels of a stream of it, or of all that are heard together.
pub fn count(m: &MediaItem, stream: u32) -> usize {
    if stream == ALL_STREAMS { all(m) } else { m.info.audio.get(stream as usize).map_or(0, |a| a.channels as usize) }
}
/// Channels of a recording, all its tracks together.
fn all(m: &MediaItem) -> usize {
    m.info.heard().iter().filter_map(|s| m.info.audio.get(*s as usize)).map(|a| a.channels as usize).sum()
}
/// The most channels that a recording of an angle has.
pub(crate) fn channels(p: &Project, s: &Sequence, angle: u32) -> usize {
    let of = |c: &Arc<Clip>| p.media_item(c.media).filter(|_| c.kind == ClipKind::Media).map_or(0, |m| all(m));
    s.audio.get(angle as usize).into_iter().flat_map(|t| &t.clips).map(of).max().unwrap_or(0)
}
/// The timeline as it is heard. `format`: of the track that the clip lies on; `pair`: of one that keeps its channels the pair (from 1) that is read, 0:
/// what they are folded to.
pub(crate) fn heard(p: &Project, s: &Arc<Sequence>, angle: Option<u32>, tracks: Recorded, format: ChannelFormat, pair: u8) -> Arc<Sequence> {
    let Some(a) = angle.filter(|_| tracks != Recorded::Own) else { return s.clone() };
    let mut q = Sequence::clone(s);
    if let Some(t) = q.audio.get_mut(a as usize) {
        let t = Arc::make_mut(t);
        if tracks == Recorded::All {
            t.feed.format = if pair > 0 { ChannelFormat::Adaptive } else { format };
        }
        let one = |c: &Arc<Clip>| -> Option<Arc<Clip>> {
            if c.kind != ClipKind::Media {
                return Some(c.clone());
            }
            let m = p.media_item(c.media)?;
            let mut n = Clip::clone(c);
            match tracks {
                Recorded::One(k) => n.stream = *m.info.heard().get(k as usize)?,
                _ => {
                    n.stream = ALL_STREAMS;
                    n.channel_order = vec![];
                    let (n_all, first) = (all(m), 2 * (pair as usize).saturating_sub(1));
                    if pair > 0 && n_all > 2 {
                        // only these two, left and right
                        n.channel_order = (0..n_all).map(|place| if place < 2 && first + place < n_all { (first + place + 1) as u8 } else { 0 }).collect()
                    }
                }
            }
            Some(Arc::new(n))
        };
        t.clips = t.clips.iter().filter_map(one).collect();
    }
    Arc::new(q)
}
/// Streams of one recording as one sound that has all their channels.
pub(crate) struct Joined {
    parts: Vec<(Arc<dyn AudioAsset>, usize)>,
    channels: usize,
}
/// Frames that are read at a time: what a channel map takes.
const CHUNK: usize = 64;
/// Channels of one stream.
const MOST: usize = 64;
impl Joined {
    pub fn new(parts: Vec<Arc<dyn AudioAsset>>) -> Option<Joined> {
        let parts: Vec<(Arc<dyn AudioAsset>, usize)> = parts.into_iter().map(|a| (a.clone(), (a.channels() as usize).max(1))).filter(|x| x.1 <= MOST).collect();
        let channels = parts.iter().map(|x| x.1).sum();
        (channels > 0).then_some(Joined { parts, channels })
    }
}
impl AudioAsset for Joined {
    fn sample_rate(&self) -> u32 {
        self.parts[0].0.sample_rate()
    }
    fn channels(&self) -> u32 {
        self.channels as u32
    }
    fn frames(&self) -> i64 {
        self.parts.iter().map(|x| x.0.frames()).max().unwrap_or(0)
    }
    fn ready(&self) -> i64 {
        self.parts.iter().map(|x| x.0.ready()).min().unwrap_or(0)
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        // (on the stack: this is read where nothing may be allocated)
        let mut part = [0.0f32; CHUNK * MOST];
        for (k, out) in out.chunks_mut(CHUNK * self.channels).enumerate() {
            let mut first = 0;
            for (a, n) in &self.parts {
                let frames = out.len() / self.channels;
                let buf = &mut part[..frames * n];
                a.read(start + (k * CHUNK) as i64, buf);
                for f in 0..frames {
                    out[f * self.channels + first..f * self.channels + first + n].copy_from_slice(&buf[f * n..(f + 1) * n]);
                }
                first += n;
            }
        }
    }
    fn wait_ready(&self, up_to: i64) -> pn_base::Result<()> {
        self.parts.iter().try_for_each(|x| x.0.wait_ready(up_to.min(x.0.frames())))
    }
    fn wait_until(&self, up_to: i64, stop: &dyn Fn() -> bool) -> pn_base::Result<()> {
        self.parts.iter().try_for_each(|x| x.0.wait_until(up_to.min(x.0.frames()), stop))
    }
    fn damage(&self) -> Vec<Damage> {
        self.parts.iter().flat_map(|x| x.0.damage()).collect()
    }
    fn peak_levels(&self) -> u32 {
        self.parts.iter().map(|x| x.0.peak_levels()).min().unwrap_or(0)
    }
    fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>) {
        let mut c = channel as usize;
        for (x, n) in &self.parts {
            if c < *n {
                return x.peaks(level, c as u32, a, b, out);
            }
            c -= n;
        }
    }
}
/// The sound of a stream, or of all of them.
pub(crate) fn asset(assets: &dyn crate::source::Assets, m: &MediaItem, stream: u32, rate: u32) -> Option<Arc<dyn AudioAsset>> {
    if stream != ALL_STREAMS {
        return assets.get(m, stream, rate);
    }
    let parts: Option<Vec<_>> = m.info.heard().into_iter().map(|s| assets.get(m, s, rate)).collect();
    Joined::new(parts?).map(|j| Arc::new(j) as Arc<dyn AudioAsset>)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_cannot_be_opened_is_said_of_all_tracks() {
        let m = MediaItem { path: "/nowhere/a.mov".into(), info: pn_model::MediaInfo { audio: vec![Default::default()], ..Default::default() }, ..Default::default() };
        let say = |stream| crate::voice::unavailable(&m, stream);
        assert_eq!(say(3), "it has no sound stream 4");
        assert_eq!(say(ALL_STREAMS), say(0));
        assert!(!say(ALL_STREAMS).contains("stream"), "{}", say(ALL_STREAMS));
    }
}
