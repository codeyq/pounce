//! Faster-than-realtime rendering: export mixdown, WAV bounce, stems.
use crate::dsp::math::Rng;
use crate::loudness::LoudnessStats;
use crate::meter::MeterFrame;
use crate::mixer::{Mixer, RenderOpts};
use crate::source::Assets;
use pn_base::{Time, Context, Id, Output, Result, Taken, bail, ensure};
use pn_media::AudioAsset;
use pn_model::{ChannelFormat, Clip, ClipKind, Project, Sequence};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Sequential mixdown of one sequence for export. Deterministic: the same snapshot gives the same samples for any block sizes.
pub struct OfflineMix {
    mixer: Mixer,
    project: Arc<Project>,
    seq: Arc<Sequence>,
    assets: Arc<dyn Assets>,
    opts: RenderOpts,
}
impl OfflineMix {
    pub fn new(p: &Arc<Project>, s: &Arc<Sequence>, rate: u32, assets: Arc<dyn Assets>) -> OfflineMix {
        OfflineMix { mixer: Mixer::new(rate), project: p.clone(), seq: s.clone(), assets, opts: RenderOpts::offline() }
    }
    pub fn with_opts(mut self, o: RenderOpts) -> OfflineMix {
        self.opts = o;
        self
    }
    /// Once this is true, `render` does not wait for media any more and fails.
    pub fn stop_with(&mut self, stop: Arc<AtomicBool>) {
        self.mixer.stop_with(stop)
    }
    /// Interleaved stereo starting at sample `start`; blocks until the media it needs is conformed.
    pub fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        ensure!(out.len().is_multiple_of(2), "interleaved stereo needs an even number of samples");
        self.mixer.render(&self.project, &self.seq, start, out, &*self.assets, &self.opts);
        check(&mut self.mixer)
    }
    /// All channels of the main output, interleaved in their order.
    pub fn render_bed(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        let n = self.seq.main_format.channels();
        ensure!(out.len().is_multiple_of(n), "{n} interleaved channels need a multiple of {n} samples");
        self.mixer.render_bed(&self.project, &self.seq, start, out, &*self.assets, &self.opts);
        check(&mut self.mixer)
    }
    /// Renders with meters.
    pub fn render_metered(&mut self, start: i64, out: &mut [f32]) -> &MeterFrame {
        self.mixer.render(&self.project, &self.seq, start, out, &*self.assets, &self.opts)
    }
}

/// An export with holes in it is not a success.
fn check(m: &mut Mixer) -> Result<()> {
    match m.take_fault() {
        Some(e) if pn_model::plugins::hosted(&e) => bail!("{e}"),
        Some(e) => bail!("cannot read the sound of {e}"),
        None => Ok(()),
    }
}

/// One thing that the mixer reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub media: Id,
    pub stream: u32,
    /// Source frames [from, to) at the rate of the mix.
    pub from: i64,
    pub to: i64,
    /// Samples of the timeline in which they are heard.
    pub at: (i64, i64),
}
/// What the mixer reads to make samples `range` of a sequence, nested timelines included: not what is muted, soloed away, another angle or
/// outside the range.
pub fn reads(p: &Project, s: &Sequence, rate: u32, range: (i64, i64)) -> Vec<Read> {
    let mut out = vec![];
    crate::engine::reads(p, s, None, range, None, rate, 0, &mut |m, stream, (from, to), at| out.push(Read { media: m.id, stream, from, to, at }));
    out
}
/// Media that sounds in `range` and cannot be opened; a render has to refuse it.
pub fn missing_media(p: &Arc<Project>, s: &Arc<Sequence>, rate: u32, range: (i64, i64), assets: &dyn Assets) -> Vec<Id> {
    missing_media_until(p, s, rate, range, assets, &|| false)
}
/// When `stop` says so, what did not open yet counts as missing.
pub fn missing_media_until(p: &Arc<Project>, s: &Arc<Sequence>, rate: u32, range: (i64, i64), assets: &dyn Assets, stop: &dyn Fn() -> bool) -> Vec<Id> {
    // all are asked for first: they open side by side
    let mut all: Vec<(Id, u32, Option<Arc<dyn AudioAsset>>)> = vec![];
    for r in reads(p, s, rate, range) {
        if !all.iter().any(|a| (a.0, a.1) == (r.media, r.stream)) {
            all.push((r.media, r.stream, p.media_item(r.media).and_then(|m| assets.get(m, r.stream, rate))));
        }
    }
    let mut out: Vec<Id> = vec![];
    for (id, _, a) in all {
        if !a.is_some_and(|a| a.wait_until(0, stop).is_ok()) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A part of a clip whose sound is silent because its data is damaged.
#[derive(Clone, Debug, PartialEq)]
pub struct DamagedSound {
    /// 0: not of one clip (the handle of a crossfade).
    pub clip: Id,
    pub media: Id,
    /// Where the damage begins in the source.
    pub source: Time,
    /// Where it is on the timeline (for clips inside compounds: as long as the compound is heard).
    pub from: Time,
    pub to: Time,
}
/// Where samples `range` of a sequence are silent because of damaged data; known for what was read so far (see `AudioAsset::damage`).
pub fn damaged_media(p: &Arc<Project>, s: &Arc<Sequence>, rate: u32, range: (i64, i64), assets: &dyn Assets) -> Vec<DamagedSound> {
    let mut out: Vec<DamagedSound> = vec![];
    for r in reads(p, s, rate, range) {
        let Some(a) = p.media_item(r.media).and_then(|m| assets.get(m, r.stream, rate)) else { continue };
        let t = |f: i64| Time::from_scale(f, a.sample_rate() as i64);
        let heard = (Time::from_scale(r.at.0, rate as i64), Time::from_scale(r.at.1, rate as i64));
        for d in a.damage().iter().filter(|d| d.from < r.to && d.to > r.from) {
            let n = out.len();
            for c in s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && c.start < heard.1 && c.end() > heard.0) {
                let place = match c.kind {
                    ClipKind::Media if (c.media, c.stream) == (r.media, r.stream) => on_timeline(c, t(d.from), t(d.to)),
                    ClipKind::Compound | ClipKind::Multicam if sounds_in(p, c, r.media, 0) => Some((c.start, c.end())),
                    _ => None,
                };
                let Some((from, to)) = place.map(|x| (x.0.max(heard.0), x.1.min(heard.1))).filter(|x| x.0 < x.1) else { continue };
                out.push(DamagedSound { clip: c.id, media: r.media, source: t(d.from), from, to });
            }
            if out.len() == n {
                out.push(DamagedSound { clip: 0, media: r.media, source: t(d.from), from: heard.0, to: heard.1 });
            }
        }
    }
    let mut seen: Vec<DamagedSound> = vec![];
    out.into_iter().for_each(|d| if !seen.contains(&d) { seen.push(d) });
    seen
}
/// The part of a clip on its timeline that shows (plays) source time [a, b). With speed ramps: the whole clip when it shows any of it.
pub fn on_timeline(c: &Clip, a: Time, b: Time) -> Option<(Time, Time)> {
    let (from, to) = c.source_range();
    let (from, to) = (from.min(to), from.max(to));
    if c.freeze {
        return (a <= from && from < b).then(|| (c.start, c.end()));
    }
    let (a, b) = (a.max(from), b.min(to));
    if a >= b {
        return None;
    }
    if c.remap.len() >= 2 || c.speed <= 0.0 {
        return Some((c.start, c.end()));
    }
    let at = |t: Time| Time(((t - from).0 as f64 / c.speed) as i64);
    let (x, y) = if c.reverse { (c.end() - at(b), c.end() - at(a)) } else { (c.start + at(a), c.start + at(b)) };
    let (x, y) = (x.clamp(c.start, c.end()), y.clamp(c.start, c.end()));
    (x < y).then_some((x, y))
}
fn sounds_in(p: &Project, c: &Clip, media: Id, depth: u8) -> bool {
    let Some(s) = p.seq(c.sequence).filter(|_| depth < crate::engine::MAX_DEPTH) else { return false };
    s.audio.iter().flat_map(|t| &t.clips).any(|c| c.enabled && match c.kind {
        ClipKind::Media => c.media == media,
        ClipKind::Compound | ClipKind::Multicam => sounds_in(p, c, media, depth + 1),
        _ => false,
    })
}

/// Renders samples [range.0, range.1) at `rate` as interleaved stereo. `progress` gets 0..1 and returns false to cancel.
pub fn render_range(
    p: &Arc<Project>,
    s: &Arc<Sequence>,
    rate: u32,
    range: (i64, i64),
    assets: &dyn Assets,
    o: &RenderOpts,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<Vec<f32>> {
    ensure!(range.1 >= range.0, "empty range");
    let n = (range.1 - range.0) as usize;
    let mut out = vec![0.0f32; n * 2];
    let mut m = Mixer::new(rate);
    let mut at = range.0;
    for c in out.chunks_mut(rate as usize * 2) {
        m.render(p, s, at, c, assets, o);
        check(&mut m)?;
        at += (c.len() / 2) as i64;
        if !progress((at - range.0) as f64 / n.max(1) as f64) {
            bail!("cancelled");
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct BounceReport {
    /// The name that the file got: another one than was asked for when that was taken meanwhile.
    #[serde(skip)]
    pub path: PathBuf,
    pub frames: i64,
    pub loudness: LoudnessStats,
    /// dBTP
    pub true_peak: f32,
    /// dBFS
    pub peak: f32,
    /// Samples that hit full scale in an integer file.
    pub clipped: u64,
}
/// Mixes a range straight into a WAV file (16 / 24 bit integer or 32 bit float) without holding it in memory. `taken`: what happens to a file that has the name at
/// the end.
pub fn bounce_wav(
    (path, taken): (&Path, Taken),
    p: &Arc<Project>,
    s: &Arc<Sequence>,
    rate: u32,
    range: (i64, i64),
    bits: u32,
    assets: &dyn Assets,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<BounceReport> {
    ensure!(range.1 > range.0, "empty range");
    let mut w = WavWriter::create(path, rate, 2, bits, taken)?;
    let mut m = Mixer::new(rate);
    let o = RenderOpts::offline();
    let mut buf = vec![0.0f32; rate as usize * 2];
    let (mut at, mut peak, mut tp) = (range.0, 0.0f32, 0.0f32);
    let mut loudness = LoudnessStats::default();
    while at < range.1 {
        let n = ((range.1 - at) as usize).min(rate as usize);
        let f = m.render(p, s, at, &mut buf[..n * 2], assets, &o);
        peak = f.master.peak.iter().fold(peak, |m, v| m.max(*v));
        tp = f.true_peak.iter().fold(tp, |m, v| m.max(*v));
        loudness = f.loudness;
        at += n as i64;
        let more = progress((at - range.0) as f64 / (range.1 - range.0) as f64);
        let r = check(&mut m).and_then(|_| w.write(&buf[..n * 2])).and_then(|_| if more { Ok(()) } else { bail!("cancelled") });
        // dropping the writer leaves what was there
        r?;
    }
    let clipped = w.clipped;
    let (_, path) = w.finish()?;
    Ok(BounceReport { path, frames: range.1 - range.0, loudness, true_peak: crate::dsp::math::db(tp), peak: crate::dsp::math::db(peak), clipped })
}
/// A sound in two parts that add up to it: what is left of it with an effect (`with`: the same timeline with that effect), and all the rest. Both are float
/// files, and the first is written in steps of 24 bits: so is the second then, where the sound is, and they add up to it without any rounding.
pub fn split_wavs(
    [(a, ta), (b, tb)]: [(&Path, Taken); 2],
    [whole, with]: [&(Arc<Project>, Arc<Sequence>); 2],
    rate: u32,
    range: (i64, i64),
    assets: &dyn Assets,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<[PathBuf; 2]> {
    ensure!(range.1 > range.0, "empty range");
    let mut w = [WavWriter::create(a, rate, 2, 32, ta)?, WavWriter::create(b, rate, 2, 32, tb)?];
    let mut m = [Mixer::new(rate), Mixer::new(rate)];
    let o = RenderOpts { meters: false, ..RenderOpts::offline() };
    let mut buf = [vec![0.0f32; rate as usize * 2], vec![0.0f32; rate as usize * 2]];
    let mut at = range.0;
    while at < range.1 {
        let n = 2 * ((range.1 - at) as usize).min(rate as usize);
        let [x, y] = &mut buf;
        for ((m, (p, s)), out) in m.iter_mut().zip([whole, with]).zip([&mut x[..n], &mut y[..n]]) {
            m.render(p, s, at, out, assets, &o);
            check(m)?;
        }
        for (x, y) in x.iter_mut().zip(y.iter_mut()).take(n) {
            *y = (*y * 8388608.0).round() / 8388608.0;
            *x -= *y;
        }
        at += n as i64 / 2;
        ensure!(progress((at - range.0) as f64 / (range.1 - range.0) as f64), "cancelled");
        w[0].write(&y[..n])?;
        w[1].write(&x[..n])?;
    }
    let [a, b] = w;
    let a = a.finish()?.1;
    match b.finish() {
        Ok(b) => Ok([a, b.1]),
        Err(e) => {
            pn_base::output::unmake(&a);
            Err(e)
        }
    }
}
/// Post-fader stems of every track in one pass: (track id, interleaved stereo). With a neutral master bus their sum is the mix.
pub fn render_stems(
    p: &Arc<Project>,
    s: &Arc<Sequence>,
    rate: u32,
    range: (i64, i64),
    assets: &dyn Assets,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<Vec<(Id, Vec<f32>)>> {
    ensure!(range.1 >= range.0, "empty range");
    let n = (range.1 - range.0) as usize;
    let mut stems: Vec<(Id, Vec<f32>)> = s.audio.iter().map(|t| (t.id, vec![0.0f32; n * 2])).collect();
    let mut m = Mixer::new(rate);
    let o = RenderOpts { meters: false, ..RenderOpts::offline() };
    let mut mix = vec![0.0f32; rate as usize * 2];
    // tracks are tapped ahead of the program bus: start early so that the head of the range is covered
    let mut at = range.0 - rate as i64 / 4;
    while at < range.1 {
        let k = ((range.1 - at) as usize).min(rate as usize);
        m.render_stems(p, s, at, &mut mix[..k * 2], assets, &o, &mut |t, first, l, r| {
            let Some((_, d)) = stems.get_mut(t) else { return };
            for i in 0..l.len() {
                let f = first + i as i64 - range.0;
                if (0..n as i64).contains(&f) {
                    d[2 * f as usize] = l[i];
                    d[2 * f as usize + 1] = r[i];
                }
            }
        });
        check(&mut m)?;
        at += k as i64;
        if !progress(((at - range.0) as f64 / n.max(1) as f64).max(0.0)) {
            bail!("cancelled");
        }
    }
    Ok(stems)
}

/// Streaming WAV writer (16 / 24 bit with TPDF dither at 16 bit, or 32 bit float; RF64 beyond 4 GiB).
pub struct WavWriter {
    f: std::io::BufWriter<Output>,
    rate: u32,
    channels: u32,
    bits: u32,
    bytes: u64,
    rng: Rng,
    pub clipped: u64,
    /// Chunks that follow the sound (tags).
    tail: Vec<u8>,
    /// Loudspeakers of the channels, 0 = not said (one and two channels mean what they mean); and which channel of what is written stands in each place.
    mask: u32,
    order: &'static [usize],
}
impl WavWriter {
    /// The file appears when it is finished; a writer that is dropped before leaves nothing and changes nothing.
    pub fn create(path: &Path, rate: u32, channels: u32, bits: u32, taken: Taken) -> Result<WavWriter> {
        ensure!(matches!(bits, 16 | 24 | 32), "WAV supports 16, 24 or 32 (float) bits, not {bits}");
        ensure!(channels >= 1 && rate > 0, "bad WAV format");
        Self::begin(path, rate, channels, bits, taken, (&[], 0))
    }
    /// For the loudspeakers of a main output: what is written is in the order of its channels.
    pub fn laid_out(path: &Path, rate: u32, format: ChannelFormat, bits: u32, taken: Taken) -> Result<WavWriter> {
        ensure!(matches!(bits, 16 | 24 | 32) && rate > 0, "WAV supports 16, 24 or 32 (float) bits, not {bits}");
        let says = if format.pairs() > 1 { crate::bed::wav_order(format) } else { (&[][..], 0) };
        Self::begin(path, rate, format.channels() as u32, bits, taken, says)
    }
    /// For loudspeakers that a mask of WAVE_FORMAT_EXTENSIBLE names; `order`: which channel of what is written stands in each place of the file.
    pub fn masked(path: &Path, rate: u32, channels: u32, bits: u32, taken: Taken, mask: u32, order: &'static [usize]) -> Result<WavWriter> {
        ensure!(matches!(bits, 16 | 24 | 32) && rate > 0 && order.len() == channels as usize, "WAV supports 16, 24 or 32 (float) bits, not {bits}");
        Self::begin(path, rate, channels, bits, taken, (order, mask))
    }
    fn begin(path: &Path, rate: u32, channels: u32, bits: u32, taken: Taken, (order, mask): (&'static [usize], u32)) -> Result<WavWriter> {
        let f = Output::create(path, taken)?;
        let f = std::io::BufWriter::with_capacity(1 << 20, f);
        let mut w = WavWriter { f, rate, channels, bits, bytes: 0, rng: Rng(0x5eed), clipped: 0, tail: vec![], mask, order };
        w.header()?;
        Ok(w)
    }
    /// Chunks that are written behind the sound: whole ones, of even length.
    pub fn follow(&mut self, chunks: Vec<u8>) {
        self.tail = chunks
    }
    fn header(&mut self) -> Result<()> {
        let rest = self.tail.len() as u64;
        let kind: u16 = if self.bits == 32 { 3 } else { 1 };
        // what a format with loudspeakers says in addition
        let more: u64 = if self.mask != 0 { 24 } else { 0 };
        let big = self.bytes + rest + 100 > u32::MAX as u64;
        let sz = |n: u64| if big { u32::MAX } else { n as u32 };
        let align = self.channels * self.bits / 8;
        let mut h: Vec<u8> = vec![];
        h.extend(if big { b"RF64" } else { b"RIFF" });
        h.extend(sz(self.bytes + 72 + more + (self.bytes & 1) + rest).to_le_bytes());
        h.extend(b"WAVE");
        // room for the 64-bit sizes; a plain file keeps it as padding
        h.extend(if big { b"ds64" } else { b"JUNK" });
        h.extend(28u32.to_le_bytes());
        h.extend((self.bytes + 72 + more + (self.bytes & 1) + rest).to_le_bytes());
        h.extend(self.bytes.to_le_bytes());
        h.extend((self.bytes / align as u64).to_le_bytes());
        h.extend(0u32.to_le_bytes());
        h.extend(b"fmt ");
        h.extend((16 + more as u32).to_le_bytes());
        h.extend((if self.mask != 0 { 0xfffe } else { kind }).to_le_bytes());
        h.extend((self.channels as u16).to_le_bytes());
        h.extend(self.rate.to_le_bytes());
        h.extend((self.rate * align).to_le_bytes());
        h.extend((align as u16).to_le_bytes());
        h.extend((self.bits as u16).to_le_bytes());
        if self.mask != 0 {
            h.extend(22u16.to_le_bytes());
            h.extend((self.bits as u16).to_le_bytes());
            h.extend(self.mask.to_le_bytes());
            h.extend(kind.to_le_bytes());
            // the rest of KSDATAFORMAT_SUBTYPE_PCM and _IEEE_FLOAT
            h.extend([0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
        }
        h.extend(b"data");
        h.extend(sz(self.bytes).to_le_bytes());
        self.f.write_all(&h)?;
        Ok(())
    }
    /// Interleaved samples.
    pub fn write(&mut self, x: &[f32]) -> Result<()> {
        let own: Vec<f32>;
        let x = if self.order.windows(2).all(|w| w[0] < w[1]) {
            x
        } else {
            own = x.chunks_exact(self.order.len()).flat_map(|f| self.order.iter().map(|k| f[*k])).collect();
            &own
        };
        let r = self.put(x);
        r.with_context(|| format!("cannot write {}", self.f.get_ref().path().display()))
    }
    fn put(&mut self, x: &[f32]) -> Result<()> {
        for v in x {
            match self.bits {
                32 => self.f.write_all(&v.to_le_bytes())?,
                16 => {
                    let d = (self.rng.unit() + self.rng.unit() - 1.0) as f32;
                    let s = (*v * 32768.0 + d).round();
                    self.clipped += !(-32768.0..=32767.0).contains(&s) as u64;
                    self.f.write_all(&(s.clamp(-32768.0, 32767.0) as i16).to_le_bytes())?
                }
                _ => {
                    let s = (*v as f64 * 8_388_608.0).round();
                    self.clipped += !(-8_388_608.0..=8_388_607.0).contains(&s) as u64;
                    self.f.write_all(&(s.clamp(-8_388_608.0, 8_388_607.0) as i32).to_le_bytes()[..3])?
                }
            }
        }
        self.bytes += x.len() as u64 * self.bits as u64 / 8;
        Ok(())
    }
    /// Bytes of sound and the name the file got.
    pub fn finish(self) -> Result<(u64, PathBuf)> {
        let p = self.f.get_ref().path().to_path_buf();
        self.close().with_context(|| format!("cannot write {}", p.display()))
    }
    fn close(mut self) -> Result<(u64, PathBuf)> {
        if self.bytes & 1 == 1 {
            self.f.write_all(&[0])?;
        }
        let tail = std::mem::take(&mut self.tail);
        self.f.write_all(&tail)?;
        self.tail = tail;
        self.f.seek(SeekFrom::Start(0))?;
        self.header()?;
        self.f.flush()?;
        let bytes = self.bytes;
        let o = self.f.into_inner().map_err(|e| e.into_error())?;
        Ok((bytes, o.commit()?))
    }
}
/// Convenience for whole buffers.
pub fn write_wav(path: &Path, rate: u32, channels: u32, bits: u32, samples: &[f32]) -> Result<u64> {
    let mut w = WavWriter::create(path, rate, channels, bits, Taken::Replace)?;
    w.write(samples)?;
    Ok(w.finish()?.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wav_says_which_loudspeakers_it_is_for() {
        let dir = std::env::temp_dir().join(format!("pn-audio-wav-bed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (f, mask, order) in [(ChannelFormat::Surround51, 0x60fu32, vec![0, 1, 2, 3, 4, 5]), (ChannelFormat::Surround71, 0x63f, vec![0, 1, 2, 3, 6, 7, 4, 5])] {
            let n = f.channels();
            let x: Vec<f32> = (0..100 * n).map(|i| (i % n) as f32 * 0.1 + (i / n) as f32 * 1e-4).collect();
            for bits in [24u32, 32] {
                let p = dir.join(format!("{}-{bits}.wav", f.id()));
                let mut w = WavWriter::laid_out(&p, 48000, f, bits, Taken::Replace).unwrap();
                // (frames may come in any pieces)
                w.write(&x[..33 * n]).unwrap();
                w.write(&x[33 * n..]).unwrap();
                w.finish().unwrap();
                let b = std::fs::read(&p).unwrap();
                let (u16_at, u32_at) = (|i: usize| u16::from_le_bytes([b[i], b[i + 1]]), |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()));
                assert_eq!(u32_at(4) as usize + 8, b.len());
                let t = b.windows(4).position(|w| w == b"fmt ").unwrap();
                assert_eq!((u32_at(t + 4), u16_at(t + 8), u16_at(t + 10) as usize), (40, 0xfffe, n));
                assert_eq!((u16_at(t + 24), u16_at(t + 26) as u32, u32_at(t + 28), u16_at(t + 32)), (22, bits, mask, if bits == 32 { 3 } else { 1 }));
                assert_eq!(b[t + 34..t + 48], [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
                let d = t + 48;
                assert_eq!((&b[d..d + 4], u32_at(d + 4) as usize), (&b"data"[..], x.len() * bits as usize / 8));
                for i in 0..100 {
                    for (place, k) in order.iter().enumerate() {
                        let at = d + 8 + (i * n + place) * bits as usize / 8;
                        let y = if bits == 32 { f32::from_le_bytes(b[at..at + 4].try_into().unwrap()) } else { (i32::from_le_bytes([0, b[at], b[at + 1], b[at + 2]]) >> 8) as f32 / 8_388_608.0 };
                        assert!((y - x[i * n + k]).abs() < 2e-7, "{f:?} frame {i} place {place}");
                    }
                }
            }
        }
        // one and two channels are as they always were
        let p = dir.join("stereo.wav");
        let q = dir.join("plain.wav");
        for (w, _) in [(WavWriter::laid_out(&p, 48000, ChannelFormat::Stereo, 24, Taken::Replace), 0), (WavWriter::create(&q, 48000, 2, 24, Taken::Replace), 1)] {
            let mut w = w.unwrap();
            w.write(&[0.1, -0.2, 0.3, 0.4]).unwrap();
            w.finish().unwrap();
        }
        assert_eq!(std::fs::read(&p).unwrap(), std::fs::read(&q).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn wav_round_trips() {
        let dir = std::env::temp_dir().join(format!("pn-audio-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let x: Vec<f32> = (0..2001).map(|i| (i as f32 * 0.01).sin() * 0.9).collect();
        for bits in [16u32, 24, 32] {
            let p = dir.join(format!("{bits}.wav"));
            write_wav(&p, 48000, 1, bits, &x).unwrap();
            let b = std::fs::read(&p).unwrap();
            assert_eq!(&b[..4], b"RIFF");
            assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize + 8, b.len(), "RIFF size");
            let d = b.windows(4).position(|w| w == b"data").unwrap();
            let n = u32::from_le_bytes(b[d + 4..d + 8].try_into().unwrap()) as usize;
            assert_eq!(n, x.len() * bits as usize / 8);
            let data = &b[d + 8..d + 8 + n];
            for (i, v) in x.iter().enumerate() {
                let y = match bits {
                    16 => i16::from_le_bytes(data[i * 2..i * 2 + 2].try_into().unwrap()) as f32 / 32768.0,
                    24 => ((i32::from_le_bytes([0, data[i * 3], data[i * 3 + 1], data[i * 3 + 2]])) >> 8) as f32 / 8_388_608.0,
                    _ => f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()),
                };
                assert!((y - v).abs() < if bits == 16 { 7e-5 } else { 2e-7 }, "{bits} bit sample {i}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
