//! Waveforms (6.5): one column per device pixel at every zoom, down to single samples. Peaks come from the conformed audio in chunks; the GPU
//! finds the extent of every column, so a frame costs the CPU a few numbers per visible clip.
use super::jobs::Latest;
use pn_audio::source::{Assets, MediaAssets};
use pn_base::*;
use pn_gpu::{Buf, gpu};
use pn_media::AudioAsset;
use pn_model::*;
use pn_ui::prelude::Ui;
use pn_ui::text::KeyMap;
use std::sync::Arc;

/// Bins of a chunk, and bins of the neighbours repeated on both sides.
pub const BINS: i64 = 512;
const GUARD: i64 = 4;
const SLOT: usize = (BINS + 2 * GUARD) as usize;
/// Frames per bin of level 0 of the stored peaks; every level is four times coarser, negative levels are made from samples.
const LEVEL0: i64 = 256;
const FINEST: i32 = -4;
const SLOTS: usize = 2048;
/// Amplitude 1.0 in the stored numbers: 12 dB of headroom above full scale.
pub const UNIT: f32 = 8192.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    asset: u32,
    channel: u32,
    level: i32,
    chunk: i64,
}
/// (min, max, rms, 0) per bin.
type Data = Vec<[i16; 4]>;
pub struct Made {
    data: Data,
    /// The audio was conformed up to the end of the chunk.
    complete: bool,
}
struct Chunk {
    slot: usize,
    used: u64,
    complete: bool,
    made: f64,
}
enum Asset {
    Opening,
    Ready(Arc<dyn AudioAsset>),
    Failed,
}
struct Sound {
    media: Arc<MediaItem>,
    stream: u32,
    asset: Asset,
}
/// Frames of a bin.
pub fn bin(level: i32) -> f64 {
    LEVEL0 as f64 * 4f64.powi(level)
}
/// The coarsest level with at least one bin per column.
pub fn level_for(samples_per_px: f64, coarsest: i32) -> i32 {
    let l = (samples_per_px.max(1e-9) / LEVEL0 as f64).log(4.0).floor() as i32;
    l.clamp(FINEST, coarsest)
}
fn pack(mn: f32, mx: f32, rms: f32) -> [i16; 4] {
    let q = |v: f32| (v * UNIT).round().clamp(-32767.0, 32767.0) as i16;
    [q(mn), q(mx), q(rms), 0]
}
fn make(k: &Key, a: Arc<dyn AudioAsset>) -> Made {
    let (first, n) = (k.chunk * BINS - GUARD, SLOT as i64);
    let frames = bin(k.level);
    let ready = a.ready();
    let end = (((first + n) as f64) * frames) as i64;
    let complete = ready >= end.min(a.frames());
    let mut data = Vec::with_capacity(SLOT);
    if k.level >= 2 {
        // a bin is made of sixteen finer ones
        let (fine, per) = (k.level as u32 - 2, 256i64 << (2 * (k.level as u32 - 2)));
        let (mut v, mut rms) = (Vec::new(), Vec::new());
        a.peaks(fine, k.channel, first * 16, (first + n) * 16, &mut v);
        a.rms(fine, k.channel, first * 16, (first + n) * 16, &mut rms);
        for (i, (b, r)) in v.chunks(16).zip(rms.chunks(16)).enumerate() {
            let (mut mn, mut mx, mut sq, mut w) = (f32::MAX, f32::MIN, 0f64, 0f64);
            for (j, ([lo, hi], r)) in b.iter().zip(r).enumerate() {
                mn = mn.min(*lo);
                mx = mx.max(*hi);
                // the last one may have fewer frames
                let at = ((first + i as i64) * 16 + j as i64) * per;
                let f = (a.frames() - at).clamp(0, per) as f64;
                (sq, w) = (sq + (*r as f64).powi(2) * f, w + f);
            }
            data.push(pack(mn, mx, (sq / w.max(1.0)).sqrt() as f32));
        }
    } else {
        let (ch, per) = (a.channels() as usize, frames as i64);
        let mut buf = vec![0f32; n as usize * per as usize * ch];
        a.read(first * per, &mut buf);
        let c = (k.channel as usize).min(ch - 1);
        for b in buf.chunks_exact(per as usize * ch) {
            let (mut mn, mut mx, mut sq) = (f32::MAX, f32::MIN, 0f32);
            for f in b.chunks_exact(ch) {
                let v = f[c];
                mn = mn.min(v);
                mx = mx.max(v);
                sq += v * v;
            }
            data.push(pack(mn, mx, (sq / per as f32).sqrt()));
        }
    }
    data.resize(SLOT, [0; 4]);
    Made { data, complete }
}
/// Part of a chunk to draw.
#[derive(Copy, Clone, Debug)]
pub struct Piece {
    /// Index of the chunk's bin 0 in the peak buffer.
    pub base: u32,
    /// Bins around it that may be read: −GUARD … BINS + GUARD.
    pub lo: i32,
    pub hi: i32,
    /// Pixel range relative to the asked one.
    pub px: (f64, f64),
    /// Bin (relative to the chunk) at the first pixel, bins per pixel.
    pub bin: f64,
    pub step: f64,
}
#[derive(Default)]
pub struct Waves {
    assets: Option<Arc<MediaAssets>>,
    open: Option<Latest<u32, (Arc<MediaItem>, u32), Option<Arc<dyn AudioAsset>>>>,
    work: Option<Latest<Key, Arc<dyn AudioAsset>, Made>>,
    sounds: Vec<Sound>,
    index: KeyMap<(Id, u32), u32>,
    chunks: KeyMap<Key, Chunk>,
    free: Vec<usize>,
    buf: Option<Buf>,
    frame: u64,
    now: f64,
    ask_open: Vec<(u32, (Arc<MediaItem>, u32))>,
    asks: Vec<(Key, Arc<dyn AudioAsset>)>,
    pending: bool,
    /// How many of the sounds that were made again are known here.
    renewed: usize,
    pub spectra: super::spectra::Spectra,
}
impl Waves {
    pub fn begin(&mut self, ui: &Ui, assets: &Arc<MediaAssets>, p: &Project) {
        self.frame += 1;
        self.now = ui.time();
        self.asks.clear();
        self.ask_open.clear();
        self.pending = false;
        self.spectra.begin(self.now);
        let rate = pn_audio::PlayerConfig::default().rate;
        if self.assets.as_ref().is_none_or(|a| !Arc::ptr_eq(a, assets)) {
            let a = assets.clone();
            self.open = Some(Latest::new("pounce.sound", 2, ui.waker(), move |_, (m, stream): (Arc<MediaItem>, u32)| a.get(&m, stream, rate)));
            self.work = Some(Latest::new("pounce.wave", 2, ui.waker(), make));
            self.assets = Some(assets.clone());
        }
        // media that changed on disk or was replaced is opened again, and what was made again
        let renewed = assets.renewed_since(self.renewed);
        self.renewed += renewed.len();
        for i in 0..self.sounds.len() {
            let s = &self.sounds[i];
            let (id, again) = ((s.media.id, s.stream), renewed.contains(&s.media.path));
            if self.index.get(&id) != Some(&(i as u32)) {
                continue;
            }
            if let Some(m) = p.media.get(&id.0).filter(|m| again || m.path != s.media.path || m.info.stamp() != s.media.info.stamp()).cloned() {
                // it gets another number: what is still being made of the old one belongs to nobody
                self.index.insert(id, self.sounds.len() as u32);
                self.sounds.push(Sound { media: m, stream: id.1, asset: Asset::Opening });
                self.sounds[i].asset = Asset::Failed;
                self.spectra.forget(i as u32);
                let gone: Vec<Key> = self.chunks.keys().filter(|k| k.asset == i as u32).copied().collect();
                for k in gone {
                    self.free.extend(self.chunks.remove(&k).map(|c| c.slot));
                }
            }
        }
        if let Some(o) = &self.open {
            for (i, a) in o.results() {
                if let Some(s) = self.sounds.get_mut(i as usize).filter(|s| matches!(s.asset, Asset::Opening)) {
                    s.asset = a.map_or(Asset::Failed, Asset::Ready);
                }
            }
        }
        let done = self.work.as_ref().map(Latest::results).unwrap_or_default();
        for (k, m) in done {
            let slot = match self.chunks.get(&k) {
                Some(c) => Some(c.slot),
                None => self.slot(),
            };
            let Some(slot) = slot else { continue };
            let buf = self.buf.get_or_insert_with(|| gpu().main.buffer(SLOTS * SLOT * 8));
            buf.write(slot * SLOT * 8, &m.data);
            self.chunks.insert(k, Chunk { slot, used: self.frame, complete: m.complete, made: self.now });
        }
    }
    /// A free slot; the least recently used one when all are taken (never one shown in the last frames: the GPU may still read it).
    fn slot(&mut self) -> Option<usize> {
        if self.buf.is_none() && self.free.is_empty() && self.chunks.is_empty() {
            self.free = (0..SLOTS).rev().collect();
        }
        if let Some(s) = self.free.pop() {
            return Some(s);
        }
        let (k, _) = self.chunks.iter().filter(|(_, c)| c.used + 4 < self.frame).min_by_key(|(_, c)| c.used).map(|(k, c)| (*k, c.used))?;
        self.chunks.remove(&k).map(|c| c.slot)
    }
    pub fn end(&mut self, ui: &Ui) {
        self.spectra.end(ui.waker());
        if let Some(o) = &self.open {
            o.submit(std::mem::take(&mut self.ask_open));
        }
        if let Some(w) = &self.work {
            w.submit(std::mem::take(&mut self.asks));
        }
    }
    /// Something visible is still being read or conformed.
    pub fn pending(&self) -> bool {
        self.pending || self.spectra.pending()
    }
    pub fn asset(&self, i: u32) -> Option<Arc<dyn AudioAsset>> {
        match self.sounds.get(i as usize).map(|s| &s.asset) {
            Some(Asset::Ready(a)) => Some(a.clone()),
            _ => None,
        }
    }
    pub fn working(&self) -> bool {
        self.open.as_ref().is_some_and(Latest::working) || self.work.as_ref().is_some_and(Latest::working)
    }
    pub fn buffer(&self) -> Option<Buf> {
        self.buf.clone()
    }
    /// Sound of a media stream: (number, channels, sample rate, frames) when it is open.
    pub fn sound(&mut self, m: &Arc<MediaItem>, stream: u32) -> Option<(u32, u32, u32, i64)> {
        let i = match self.index.get(&(m.id, stream)) {
            Some(i) => *i,
            None => {
                let i = self.sounds.len() as u32;
                self.sounds.push(Sound { media: m.clone(), stream, asset: Asset::Opening });
                self.index.insert((m.id, stream), i);
                i
            }
        };
        let s = &self.sounds[i as usize];
        match &s.asset {
            Asset::Ready(a) => Some((i, a.channels().max(1), a.sample_rate(), a.frames())),
            Asset::Opening => {
                if !self.ask_open.iter().any(|x| x.0 == i) {
                    self.ask_open.push((i, (s.media.clone(), s.stream)));
                }
                self.pending = true;
                None
            }
            Asset::Failed => None,
        }
    }
    /// How far the conforming of a sound is, None when it is complete.
    pub fn progress(&self, asset: u32) -> Option<f32> {
        match &self.sounds.get(asset as usize)?.asset {
            Asset::Ready(a) if a.ready() < a.frames() => Some(a.ready() as f32 / a.frames().max(1) as f32),
            _ => None,
        }
    }
    /// What to draw for `n` pixels that start at sample `s0` and advance by `spp` samples each (negative: backwards). Missing chunks are asked
    /// for and left out.
    pub fn pieces(&mut self, asset: u32, channel: u32, s0: f64, spp: f64, n: f64, out: &mut Vec<Piece>) {
        let Some(Sound { asset: Asset::Ready(a), .. }) = self.sounds.get(asset as usize) else { return };
        if n <= 0.0 || spp == 0.0 {
            return;
        }
        let a = a.clone();
        let level = level_for(spp.abs(), a.peak_levels() as i32 + 1);
        let b = bin(level);
        let (from, to) = (s0.min(s0 + spp * n), s0.max(s0 + spp * n));
        let last = ((a.frames() as f64 / b).ceil() as i64 - 1).div_euclid(BINS);
        let (c0, c1) = ((from / b).floor() as i64, (to / b).floor() as i64);
        for chunk in c0.div_euclid(BINS).max(0)..=c1.div_euclid(BINS).min(last) {
            let key = Key { asset, channel, level, chunk };
            let stale = match self.chunks.get_mut(&key) {
                Some(c) => {
                    c.used = self.frame;
                    !c.complete && self.now - c.made > 0.3
                }
                None => true,
            };
            if stale {
                self.asks.push((key, a.clone()));
                self.pending = true;
            }
            let Some(c) = self.chunks.get(&key) else { continue };
            self.pending |= !c.complete;
            // pixels that start in this chunk
            let (x0, x1) = ((chunk * BINS) as f64 * b, ((chunk + 1) * BINS) as f64 * b);
            let (p0, p1) = if spp > 0.0 { ((x0 - s0) / spp, (x1 - s0) / spp) } else { ((x1 - s0) / spp, (x0 - s0) / spp) };
            let (p0, p1) = (p0.max(0.0).ceil(), p1.min(n).ceil());
            if p1 <= p0 {
                continue;
            }
            let at = s0 + spp * p0;
            out.push(Piece {
                base: (c.slot * SLOT) as u32 + GUARD as u32,
                lo: -GUARD as i32,
                hi: (BINS + GUARD) as i32,
                px: (p0, p1),
                bin: at / b - (chunk * BINS) as f64,
                step: spp / b,
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_audio::MemAsset;
    #[test]
    fn levels() {
        assert_eq!(level_for(256.0, 8), 0);
        assert_eq!(level_for(1023.0, 8), 0);
        assert_eq!(level_for(1024.0, 8), 1);
        assert_eq!(level_for(255.0, 8), -1);
        assert_eq!(level_for(0.3, 8), FINEST);
        assert_eq!(level_for(1e12, 5), 5);
        for spp in [1.0, 3.0, 40.0, 700.0, 30_000.0] {
            let per = spp / bin(level_for(spp, 12));
            assert!((1.0..4.001).contains(&per), "{spp}: {per}");
        }
    }
    #[test]
    fn bins_hold_extent_and_energy() {
        // a 1 kHz sine of amplitude 0.5
        let n = 48_000 * 60;
        let x: Vec<f32> = (0..n).map(|i| (i as f32 * 1000.0 / 48_000.0 * std::f32::consts::TAU).sin() * 0.5).collect();
        let a: Arc<dyn AudioAsset> = Arc::new(MemAsset::mono(48_000, x));
        for level in [-4, -1, 0, 1, 2, 3] {
            let m = make(&Key { asset: 0, channel: 0, level, chunk: if level < 2 { 1 } else { 0 } }, a.clone());
            assert_eq!(m.data.len(), SLOT);
            assert!(m.complete);
            let (mut mx, mut sq, mut k) = (0f32, 0f32, 0f32);
            // (the sound ends inside the chunks of coarse levels)
            for d in m.data.iter().filter(|d| d[1] > 0) {
                mx = mx.max(d[1] as f32 / UNIT);
                sq += (d[2] as f32 / UNIT).powi(2);
                k += 1.0;
            }
            assert!((mx - 0.5).abs() < 0.01, "{level} {mx}");
            let rms = (sq / k).sqrt();
            assert!((rms - 0.3536).abs() < 0.02, "{level} {rms}");
        }
    }
}
