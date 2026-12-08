//! Spectrograms on clips of sound: tiles of a fixed number of columns, at steps of the recording that double, made in the background. Low is below; equal steps per
//! octave from 40 Hz to 20 kHz.
use super::jobs::Latest;
use pn_audio::analysis::spectrum::{Analyzer, heat};
use pn_base::*;
use pn_gpu::{Tex, fmt, gpu};
use pn_media::AudioAsset;
use pn_ui::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

/// Columns and rows of a tile.
pub const COLS: usize = 256;
pub const ROWS: usize = 96;
/// Frames per column of the finest tiles.
const FINEST: i64 = 64;
const LOW: f64 = 40.0;
const HIGH: f64 = 20000.0;
/// Level of black and of white, dB.
const DARK: f32 = -100.0;
const LIGHT: f32 = -6.0;
/// Tiles that are kept (each of them 96 kB).
const KEPT: usize = 600;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub asset: u32,
    /// 0: the mean of all channels, else the channel from 1 on.
    pub channel: u32,
    pub level: u8,
    pub tile: i64,
}
pub fn hop(level: u8) -> i64 {
    FINEST << level
}
/// The level with at least one column per pixel.
pub fn level_for(samples_per_px: f64) -> u8 {
    (samples_per_px.max(1.0) / FINEST as f64).log2().floor().clamp(0.0, 16.0) as u8
}
pub struct Made {
    pub px: Vec<u8>,
    /// The sound was there up to its end.
    pub complete: bool,
    /// So much of it was there.
    pub ready: i64,
}
/// BGRA of a tile.
pub fn make(k: &Key, a: &Arc<dyn AudioAsset>) -> Made {
    let (h, ch) = (hop(k.level), a.channels().max(1) as usize);
    let ready = a.ready();
    // short windows where it is looked at closely: what happens is seen when, else which tone it is
    let n = (4 * h as usize).next_power_of_two().clamp(1024, 4096);
    let mut an = Analyzer::new(n, a.sample_rate());
    let (mut buf, mut mono) = (vec![0f32; n * ch], vec![0f32; n]);
    let mut px = vec![0u8; COLS * ROWS * 4];
    let first = k.tile * COLS as i64 * h;
    let high = HIGH.min(0.47 * a.sample_rate() as f64);
    for col in 0..COLS {
        let mid = first + col as i64 * h + h / 2;
        if mid >= a.frames() {
            break;
        }
        let at = mid - n as i64 / 2;
        buf.fill(0.0);
        // (in front of the beginning there is silence)
        let skip = (-at).clamp(0, n as i64) as usize;
        a.read(at.max(0), &mut buf[skip * ch..]);
        for (m, f) in mono.iter_mut().zip(buf.chunks_exact(ch)) {
            *m = if k.channel == 0 { f.iter().sum::<f32>() / ch as f32 } else { f[(k.channel as usize - 1).min(ch - 1)] };
        }
        for (b, v) in an.log_bands(&mono, ROWS, LOW, high).into_iter().enumerate() {
            let c = heat((v - DARK) / (LIGHT - DARK)).map(|x| (x * 255.0 + 0.5) as u8);
            let i = ((ROWS - 1 - b) * COLS + col) * 4;
            px[i..i + 4].copy_from_slice(&[c[2], c[1], c[0], 255]);
        }
    }
    let end = (first + COLS as i64 * h + n as i64).min(a.frames());
    Made { px, complete: ready >= end, ready }
}
struct Tile {
    tex: Tex,
    used: u64,
    complete: bool,
    made: f64,
    /// So much of the sound was conformed.
    ready: i64,
}
type Work = Latest<Key, Arc<dyn AudioAsset>, (Tex, bool, i64)>;
#[derive(Default)]
pub struct Spectra {
    work: Option<Work>,
    tiles: HashMap<Key, Tile>,
    asks: Vec<(Key, Arc<dyn AudioAsset>)>,
    frame: u64,
    now: f64,
    pending: bool,
    stuck: bool,
}
impl Spectra {
    pub fn begin(&mut self, now: f64) {
        self.frame += 1;
        self.now = now;
        self.asks.clear();
        self.pending = false;
        self.stuck = false;
        let done = self.work.as_ref().map(Latest::results).unwrap_or_default();
        for (k, (tex, complete, ready)) in done {
            if self.tiles.len() >= KEPT
                && let Some(old) = self.tiles.iter().filter(|t| t.1.used + 4 < self.frame).min_by_key(|t| t.1.used).map(|t| *t.0)
            {
                self.tiles.remove(&old);
            }
            self.tiles.insert(k, Tile { tex, used: self.frame, complete, made: self.now, ready });
        }
    }
    pub fn end(&mut self, waker: Waker) {
        if self.asks.is_empty() && self.work.is_none() {
            return;
        }
        let work = self.work.get_or_insert_with(|| {
            Latest::new("pounce.spectra", 2, waker, |k: &Key, a: Arc<dyn AudioAsset>| {
                let m = make(k, &a);
                (gpu().main.texture_from(COLS as u32, ROWS as u32, fmt::BGRA8, &m.px), m.complete, m.ready)
            })
        });
        work.submit(std::mem::take(&mut self.asks));
    }
    /// The sounds of an asset are others from now on.
    pub fn forget(&mut self, asset: u32) {
        self.tiles.retain(|k, _| k.asset != asset);
    }
    pub fn pending(&self) -> bool {
        self.pending
    }
    pub fn stuck(&self) -> bool {
        self.stuck
    }
    /// What lies in `r`, whose left edge is sample `s0` and whose device pixels are `spp` samples each (negative: backwards).
    pub fn draw(&mut self, ui: &mut Ui, r: Rect, (asset, channel): (u32, u32), a: &Arc<dyn AudioAsset>, s0: f64, spp: f64, strength: f32) {
        let px = ui.draw.scale as f64;
        let n = r.w as f64 * px;
        if n <= 0.0 || spp == 0.0 {
            return;
        }
        let level = level_for(spp.abs());
        let span = (COLS as i64 * hop(level)) as f64;
        let (from, to) = (s0.min(s0 + spp * n).max(0.0), s0.max(s0 + spp * n).min(a.frames() as f64));
        if to <= from {
            return;
        }
        for tile in (from / span).floor() as i64..=((to - 1e-6) / span).floor() as i64 {
            let key = Key { asset, channel, level, tile };
            let stale = match self.tiles.get_mut(&key) {
                Some(t) => {
                    t.used = self.frame;
                    !t.complete && t.ready != a.ready() && self.now - t.made > 0.3
                }
                None => true,
            };
            if stale {
                self.asks.push((key, a.clone()));
                self.pending = true;
            }
            let Some(t) = self.tiles.get(&key) else { continue };
            let gone_on = self.now - t.made < super::wave::STUCK;
            self.pending |= !t.complete && gone_on;
            self.stuck |= !t.complete && !gone_on;
            // where it lies, cut to what is asked for
            let x = |s: f64| ((s - s0) / spp).clamp(0.0, n);
            let (a0, a1) = ((tile as f64 * span).max(from), ((tile + 1) as f64 * span).min(to));
            let (x0, x1) = (x(a0).min(x(a1)), x(a0).max(x(a1)));
            if x1 - x0 < 0.01 {
                continue;
            }
            let u = |x: f64| ((s0 + spp * x) / span - tile as f64) as f32;
            let o = ImageOpts { uv: [u(x0), 0.0, u(x1), 1.0], tint: pn_ui::theme::strength(strength), opaque: true, ..Default::default() };
            ui.draw.image(rect(r.x + (x0 / px) as f32, r.y, ((x1 - x0) / px) as f32, r.h), &t.tex, &o);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_audio::MemAsset;
    /// Which row of a tile a frequency is in.
    fn row(hz: f64) -> f64 {
        (1.0 - (hz / LOW).ln() / (HIGH / LOW).ln()) * ROWS as f64 - 0.5
    }
    /// A tone is in its row in every column in which it sounds, at every level; nothing is where nothing is.
    #[test]
    fn tones_are_in_their_rows() {
        let rate = 48_000;
        let n = rate as usize * 12;
        // a second of 200 Hz, a second of 3 kHz, in turn; the right channel silent
        let x: Vec<f32> = (0..n).flat_map(|i| { let hz = if (i / rate as usize) % 2 == 0 { 200.0 } else { 3000.0 }; [(i as f32 * hz / rate as f32 * std::f32::consts::TAU).sin() * 0.5, 0.0] }).collect();
        let a: Arc<dyn AudioAsset> = Arc::new(MemAsset::new(rate, 2, x));
        for level in [0u8, 2, 4, 6] {
            let h = hop(level);
            for tile in 0..3i64 {
                let m = make(&Key { asset: 0, channel: 1, level, tile }, &a);
                assert!(m.complete);
                let light = |c: usize, r: usize| m.px[(r * COLS + c) * 4..(r * COLS + c) * 4 + 3].iter().map(|v| *v as u32).sum::<u32>();
                for c in 0..COLS {
                    let at = (tile * COLS as i64 + c as i64) * h + h / 2;
                    if at >= n as i64 {
                        assert!((0..ROWS).all(|r| light(c, r) < 8), "behind the end");
                        continue;
                    }
                    // away from where one tone becomes the other
                    let into = (at % rate as i64).min(rate as i64 - at % rate as i64);
                    if into < 2600 {
                        continue;
                    }
                    let hz = if (at / rate as i64) % 2 == 0 { 200.0 } else { 3000.0 };
                    let best = (0..ROWS).max_by_key(|r| light(c, *r)).unwrap();
                    assert!((best as f64 - row(hz)).abs() < 2.5, "level {level} tile {tile} column {c}: row {best} of {:.1}", row(hz));
                }
            }
        }
        let silent = make(&Key { asset: 0, channel: 2, level: 2, tile: 0 }, &a);
        assert!(silent.px.chunks(4).all(|p| p[0] < 8 && p[1] < 2 && p[2] < 2));
        for (spp, want) in [(1.0, 0), (64.0, 0), (127.0, 0), (128.0, 1), (1000.0, 3), (1e9, 16)] {
            assert_eq!(level_for(spp), want, "{spp}");
            assert!(hop(level_for(spp)) as f64 <= spp.max(64.0));
        }
    }
}
