//! Conformed audio on disk: interleaved f32 samples plus min/max peaks, memory mapped. Files get their final name only when complete, so a
//! crash never leaves a cache entry that looks valid.
use memmap2::{Mmap, MmapMut, MmapOptions, MmapRaw};
use parking_lot::RwLock;
use pn_base::*;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering::*};

/// Frames per bin of the finest peak level, and the ratio between levels.
pub const BIN: i64 = 256;
const RATIO: i64 = 4;
pub fn levels(frames: i64) -> u32 {
    let mut n = bins(frames, 0);
    let mut l = 1;
    while n > 8 && l < 16 {
        n = (n + RATIO - 1) / RATIO;
        l += 1
    }
    l
}
pub fn bins(frames: i64, level: u32) -> i64 {
    let per = BIN * RATIO.pow(level);
    (frames + per - 1) / per
}
fn peak_len(frames: i64, channels: u32) -> usize {
    (0..levels(frames)).map(|l| bins(frames, l) as usize).sum::<usize>() * channels as usize
}
/// Index of a bin in the peak array: level after level, channel after channel.
fn peak_at(frames: i64, channels: u32, level: u32, channel: u32, bin: i64) -> usize {
    (0..level).map(|l| bins(frames, l) as usize).sum::<usize>() * channels as usize
        + bins(frames, level) as usize * channel as usize
        + bin as usize
}
fn pack(v: [f32; 2]) -> u64 {
    (v[0].to_bits() as u64) << 32 | v[1].to_bits() as u64
}
fn unpack(v: u64) -> [f32; 2] {
    [f32::from_bits((v >> 32) as u32), f32::from_bits(v as u32)]
}
/// Extent and RMS of every bin.
enum Peaks {
    Building(Vec<AtomicU64>, Vec<AtomicU32>),
    /// Native-endian: a u64 per bin, then an f32 per bin.
    Mapped(Mmap),
}
/// Bytes of a bin.
const KEPT: usize = 8 + 4;
/// A bin that is being made.
#[derive(Clone, Copy)]
struct Acc {
    ext: [f32; 2],
    kids: i64,
    sq: f64,
    n: i64,
}
const NOTHING: Acc = Acc { ext: [f32::MAX, f32::MIN], kids: 0, sq: 0.0, n: 0 };
enum Samples {
    File(Mmap),
    /// Being written: regions below `ready` never change again.
    Growing(MmapRaw),
}
pub struct Store {
    samples: Samples,
    peaks: RwLock<Arc<Peaks>>,
    pub channels: u32,
    pub frames: i64,
    /// Frames that may be read, from the start.
    pub ready: AtomicI64,
    /// Ranges that are silent because their data cannot be decoded.
    damage: RwLock<Vec<(i64, i64)>>,
}
/// Exclusive writer of a store under construction.
pub struct Build {
    pub store: Arc<Store>,
    file: Option<File>,
    tmp: PathBuf,
    data: PathBuf,
    peaks_path: PathBuf,
    done: i64,
    /// Per channel: the bin of every level that is being made.
    acc: Vec<Vec<Acc>>,
    made: Vec<i64>,
    finished: bool,
}
pub struct Paths {
    pub data: PathBuf,
    pub peaks: PathBuf,
}
pub fn dir() -> PathBuf {
    let d = cache_dir().join("audio");
    let _ = std::fs::create_dir_all(&d);
    d
}
fn map(f: &File, len: usize) -> Result<Mmap> {
    // SAFETY: cache files are written once under another name and never modified afterwards.
    let m = unsafe { MmapOptions::new().len(len).map(f) }?;
    Ok(m)
}
impl Store {
    /// A complete cache entry of the expected size, if there is one.
    pub fn open(p: &Paths, channels: u32, frames: i64) -> Option<Store> {
        let len = frames as usize * channels as usize * 4;
        let plen = peak_len(frames, channels) * KEPT;
        let (f, k) = (File::open(&p.data).ok()?, File::open(&p.peaks).ok()?);
        if f.metadata().ok()?.len() != len as u64 || k.metadata().ok()?.len() != plen as u64 || len == 0 {
            return None;
        }
        // recently used entries survive cleaning
        let _ = f.set_modified(std::time::SystemTime::now());
        let (s, k) = (map(&f, len).ok()?, map(&k, plen).ok()?);
        let _ = s.advise_range(memmap2::Advice::WillNeed, 0, len.min(2 << 20));
        Some(Store {
            samples: Samples::File(s),
            peaks: RwLock::new(Arc::new(Peaks::Mapped(k))),
            channels,
            frames,
            ready: AtomicI64::new(frames),
            // written before the data file gets its name
            damage: RwLock::new(match std::fs::read(p.data.with_extension("bad")) {
                Ok(b) => serde_json::from_slice(&b).ok()?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
                Err(_) => return None,
            }),
        })
    }
    pub fn damage(&self) -> Vec<(i64, i64)> {
        self.damage.read().clone()
    }
    pub fn set_damage(&self, d: Vec<(i64, i64)>) {
        *self.damage.write() = d
    }
    /// Copy frames [start, start + out.len() / channels) into out; what is not there yet is silence.
    pub fn read(&self, start: i64, out: &mut [f32]) {
        let ch = self.channels as usize;
        let n = (out.len() / ch) as i64;
        let ready = self.ready.load(Acquire);
        let (a, b) = (start.clamp(0, ready), start.saturating_add(n).clamp(0, ready));
        if a >= b {
            return out.fill(0.0);
        }
        let head = (a - start) as usize * ch;
        let len = (b - a) as usize * ch;
        out[..head].fill(0.0);
        out[head + len..].fill(0.0);
        let dst = &mut out[head..head + len];
        match &self.samples {
            Samples::File(m) => {
                let bytes = &m[a as usize * ch * 4..b as usize * ch * 4];
                bytemuck::cast_slice_mut::<f32, u8>(dst).copy_from_slice(bytes)
            }
            Samples::Growing(m) => {
                // SAFETY: a..b lies below `ready` (Acquire), so inside the map and no longer written; f32 has no invalid bit patterns.
                unsafe { std::ptr::copy_nonoverlapping(m.as_ptr().add(a as usize * ch * 4), dst.as_mut_ptr().cast::<u8>(), len * 4) }
            }
        }
    }
    /// Bring a range into memory in the background.
    pub fn prefetch(&self, start: i64, frames: i64) {
        let ch = self.channels as usize * 4;
        let (a, b) = (start.clamp(0, self.frames) as usize * ch, start.saturating_add(frames).clamp(0, self.frames) as usize * ch);
        if let (Samples::File(m), true) = (&self.samples, b > a) {
            let a = a & !16383;
            let _ = m.advise_range(memmap2::Advice::WillNeed, a, b - a);
        }
    }
    pub fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>) {
        let p = self.peaks.read().clone();
        let (count, n) = (bins(self.frames, level), levels(self.frames));
        for i in a..b {
            if level >= n || channel >= self.channels || i < 0 || i >= count {
                out.push([0.0; 2]);
                continue;
            }
            let k = peak_at(self.frames, self.channels, level, channel, i);
            out.push(unpack(match &*p {
                Peaks::Building(v, _) => v[k].load(Relaxed),
                Peaks::Mapped(m) => u64::from_ne_bytes(m[k * 8..k * 8 + 8].try_into().unwrap()),
            }))
        }
    }
    pub fn rms(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<f32>) {
        let p = self.peaks.read().clone();
        let (count, n, all) = (bins(self.frames, level), levels(self.frames), peak_len(self.frames, self.channels));
        for i in a..b {
            if level >= n || channel >= self.channels || i < 0 || i >= count {
                out.push(0.0);
                continue;
            }
            let k = peak_at(self.frames, self.channels, level, channel, i);
            out.push(f32::from_bits(match &*p {
                Peaks::Building(_, v) => v[k].load(Relaxed),
                Peaks::Mapped(m) => u32::from_ne_bytes(m[all * 8 + k * 4..all * 8 + k * 4 + 4].try_into().unwrap()),
            }))
        }
    }
}
impl Build {
    pub fn create(p: &Paths, channels: u32, frames: i64) -> Result<Build> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let len = frames as usize * channels as usize * 4;
        ensure!(frames >= 0 && channels > 0 && len < 1 << 46, "audio of {frames} frames is too long");
        let tmp = p.data.with_extension(format!("part{}-{}", std::process::id(), SEQ.fetch_add(1, Relaxed)));
        let growing = (|| -> Result<(File, MmapRaw)> {
            let f = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&tmp)?;
            f.set_len(len as u64)?;
            let m = MmapOptions::new().len(len).map_raw_read_only(&f)?;
            Ok((f, m))
        })();
        let (file, map) = match growing {
            _ if len == 0 => (None, MmapRaw::from(MmapMut::map_anon(16)?)),
            Ok((f, m)) => (Some(f), m),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                // no cache directory or no space: keep it in memory when that is reasonable
                ensure!((len as u64) < sys::physical_memory() / 8, "cannot write the audio cache in {}: {e:#}", dir().display());
                logw!("media", "audio cache in {} is not writable ({e:#}); keeping {} MB in memory", dir().display(), len >> 20);
                (None, MmapRaw::from(MmapMut::map_anon(len)?))
            }
        };
        let len = peak_len(frames, channels);
        let (peaks, rms) = ((0..len).map(|_| AtomicU64::new(0)).collect(), (0..len).map(|_| AtomicU32::new(0)).collect());
        let store = Arc::new(Store {
            samples: Samples::Growing(map),
            peaks: RwLock::new(Arc::new(Peaks::Building(peaks, rms))),
            channels,
            frames,
            ready: AtomicI64::new(0),
            damage: RwLock::default(),
        });
        let n = levels(frames) as usize;
        Ok(Build {
            store,
            file,
            tmp,
            data: p.data.clone(),
            peaks_path: p.peaks.clone(),
            done: 0,
            acc: vec![vec![NOTHING; n]; channels as usize],
            made: vec![0; n],
            finished: false,
        })
    }
    pub fn position(&self) -> i64 {
        self.done
    }
    /// Append interleaved frames (what exceeds the announced length is dropped) and publish them.
    pub fn append(&mut self, x: &[f32]) -> Result<()> {
        let ch = self.store.channels as usize;
        let n = ((x.len() / ch) as i64).min(self.store.frames - self.done).max(0);
        let x = &x[..n as usize * ch];
        if n == 0 {
            return Ok(());
        }
        let at = self.done as u64 * ch as u64 * 4;
        match (&self.file, &self.store.samples) {
            (Some(f), _) => f
                .write_all_at(bytemuck::cast_slice(x), at)
                .with_context(|| format!("cannot write the audio cache in {} (disk full?)", dir().display()))?,
            (None, Samples::Growing(m)) => {
                // SAFETY: anonymous map of the announced length; this is the only writer and readers stay below `ready`.
                unsafe { std::ptr::copy_nonoverlapping(x.as_ptr().cast::<u8>(), m.as_mut_ptr().add(at as usize), x.len() * 4) }
            }
            _ => bail!("audio cache is read-only"),
        }
        self.add_peaks(x);
        self.done += n;
        self.store.ready.store(self.done, Release);
        Ok(())
    }
    fn add_peaks(&mut self, x: &[f32]) {
        let ch = self.store.channels as usize;
        let mut frame = self.done;
        let mut rest = x;
        while !rest.is_empty() {
            let take = ((BIN - frame % BIN) as usize).min(rest.len() / ch);
            let (part, r) = rest.split_at(take * ch);
            for c in 0..ch {
                let a = &mut self.acc[c][0];
                for v in part.iter().skip(c).step_by(ch) {
                    a.ext = [a.ext[0].min(*v), a.ext[1].max(*v)];
                    a.sq += *v as f64 * *v as f64
                }
                a.n += take as i64;
            }
            frame += take as i64;
            rest = r;
            if frame % BIN == 0 || frame == self.store.frames {
                self.close_bin(0)
            }
        }
    }
    /// The current bin of a level is complete: store it and fold it into its parent.
    fn close_bin(&mut self, level: usize) {
        let s = &self.store;
        let p = s.peaks.read().clone();
        let Peaks::Building(v, rms) = &*p else { return };
        let bin = self.made[level];
        for c in 0..s.channels {
            let x = std::mem::replace(&mut self.acc[c as usize][level], NOTHING);
            if bin < bins(s.frames, level as u32) {
                let k = peak_at(s.frames, s.channels, level as u32, c, bin);
                v[k].store(pack(x.ext), Relaxed);
                rms[k].store(((x.sq / x.n.max(1) as f64).sqrt() as f32).to_bits(), Relaxed)
            }
            if let Some(a) = self.acc[c as usize].get_mut(level + 1) {
                a.ext = [a.ext[0].min(x.ext[0]), a.ext[1].max(x.ext[1])];
                (a.kids, a.sq, a.n) = (a.kids + 1, a.sq + x.sq, a.n + x.n)
            }
        }
        self.made[level] += 1;
        let last = self.made[level] == bins(s.frames, level as u32);
        if level + 1 < self.made.len() && (self.made[level] % RATIO == 0 || last) && self.acc[0][level + 1].kids > 0 {
            self.close_bin(level + 1)
        }
    }
    /// Silence up to the announced length.
    pub fn fill(&mut self) -> Result<()> {
        let silence = vec![0.0; 8192 * self.store.channels as usize];
        while self.done < self.store.frames {
            self.append(&silence)?
        }
        Ok(())
    }
    /// Write the peaks and give both files their final names.
    pub fn finish(mut self, keep: bool) -> Result<()> {
        self.fill()?;
        // (dropped unfinished, its file goes)
        self.finished = keep;
        if !keep {
            return Ok(());
        }
        let bad = self.data.with_extension("bad");
        let damage = self.store.damage();
        let notes = serde_json::to_vec(&damage)?;
        let damaged = !damage.is_empty();
        let Some(f) = &self.file else { return Ok(()) };
        let bytes = {
            let p = self.store.peaks.read().clone();
            let Peaks::Building(v, rms) = &*p else { return Ok(()) };
            v.iter().flat_map(|x| x.load(Relaxed).to_ne_bytes()).chain(rms.iter().flat_map(|x| x.load(Relaxed).to_ne_bytes())).collect::<Vec<u8>>()
        };
        let r = (|| -> Result<()> {
            f.sync_all()?;
            match damaged {
                true => write_atomic(&bad, &notes)?,
                false => drop(std::fs::remove_file(&bad)),
            }
            write_atomic(&self.peaks_path, &bytes)?;
            std::fs::rename(&self.tmp, &self.data)?;
            Ok(())
        })();
        match r {
            Ok(()) => {
                if let Ok(k) = File::open(&self.peaks_path).map_err(Into::into).and_then(|f| map(&f, bytes.len())) {
                    *self.store.peaks.write() = Arc::new(Peaks::Mapped(k))
                }
            }
            Err(e) => {
                // the audio is usable, it just will not be there next time
                logw!("media", "the audio cache entry could not be kept: {e:#}");
                let _ = std::fs::remove_file(&self.tmp);
            }
        }
        Ok(())
    }
}
impl Drop for Build {
    fn drop(&mut self) {
        if !self.finished && self.file.is_some() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}
/// Remove abandoned temporary files and the least recently used entries beyond `budget` bytes. Only what Pounce made in its own folder.
pub fn clean(budget: u64) {
    pn_base::cache::trim("audio", budget, &|n| n.strip_suffix(".f32").map_or(vec![], |k| ["f32", "peaks", "bad"].map(|e| format!("{k}.{e}")).into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paths(name: &str) -> Paths {
        let d = std::env::temp_dir().join(format!("pn-store-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Paths { data: d.join(format!("{name}.f32")), peaks: d.join(format!("{name}.peaks")) }
    }
    #[test]
    fn build_read_reopen() {
        let p = paths("a");
        let (ch, frames) = (2u32, 100_003i64);
        let x: Vec<f32> = (0..frames * 2).map(|i| ((i * 37 % 2001) as f32 / 1000. - 1.) * if i % 2 == 0 { 1. } else { 0.5 }).collect();
        let mut b = Build::create(&p, ch, frames).unwrap();
        let s = b.store.clone();
        assert!(Store::open(&p, ch, frames).is_none());
        let mut out = vec![9.0; 8];
        s.read(0, &mut out);
        assert!(out.iter().all(|v| *v == 0.0));
        for c in x.chunks(7777 * 2) {
            b.append(c).unwrap();
            let r = b.position();
            assert_eq!(s.ready.load(Acquire), r);
            let mut o = vec![9.0; 20];
            s.read(r - 5, &mut o);
            assert_eq!(&o[..10], &x[(r as usize - 5) * 2..r as usize * 2]);
            assert!(o[10..].iter().all(|v| *v == 0.0));
        }
        b.append(&[1.0; 64]).unwrap();
        b.finish(true).unwrap();
        let t = Store::open(&p, ch, frames).unwrap();
        assert!(Store::open(&p, ch, frames + 1).is_none() && Store::open(&p, 1, frames).is_none());
        for s in [&*s, &t] {
            let mut o = vec![9.0; 40];
            s.read(-5, &mut o);
            assert!(o[..10].iter().all(|v| *v == 0.0));
            assert_eq!(o[10..], x[..30]);
            s.read(frames - 5, &mut o);
            assert_eq!(o[..10], x[x.len() - 10..]);
            for level in 0..levels(frames) {
                for c in 0..2u32 {
                    let mut v = vec![];
                    s.peaks(level, c, -1, bins(frames, level) + 1, &mut v);
                    assert_eq!((v[0], *v.last().unwrap()), ([0.0; 2], [0.0; 2]));
                    let per = (BIN * RATIO.pow(level)) as usize;
                    for (i, w) in v[1..v.len() - 1].iter().enumerate() {
                        let part = &x[i * per * 2..((i + 1) * per * 2).min(x.len())];
                        let (lo, hi) =
                            part.iter().skip(c as usize).step_by(2).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
                        assert_eq!(*w, [lo, hi], "level {level} bin {i}");
                    }
                }
            }
        }
        assert!(levels(frames) >= 4);
        // an abandoned build leaves nothing
        let p = paths("b");
        drop(Build::create(&p, 1, 1000).unwrap());
        assert_eq!(
            std::fs::read_dir(p.data.parent().unwrap())
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("b."))
                .count(),
            0
        );
        // short input is padded, empty input works
        let mut b = Build::create(&p, 1, 1000).unwrap();
        b.append(&[0.5; 10]).unwrap();
        let s = b.store.clone();
        b.finish(true).unwrap();
        let mut o = [9.0; 4];
        s.read(8, &mut o);
        assert_eq!((o, s.ready.load(Acquire)), ([0.5, 0.5, 0.0, 0.0], 1000));
        Build::create(&paths("c"), 2, 0).unwrap().finish(true).unwrap();
        std::fs::remove_dir_all(p.data.parent().unwrap()).unwrap();
    }
}
