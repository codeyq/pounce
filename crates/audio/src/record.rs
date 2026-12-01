//! Recording from an input device. The device callback only copies into a ring; a thread writes a WAV file whose header is right at every
//! moment (a crash loses at most a second). Where the first sample belongs in time is known to the sample: the device says at which host
//! time it was at the microphone, and the player knows which timeline position was heard at that time.
use crate::device::input::{Input, InputInfo};
use crate::device::{self, host_time_ns};
use crate::listen::Listen;
use parking_lot::Mutex;
use pn_base::{Context, Result, ensure, logw};
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::time::Duration;

/// Where sound comes from.
#[derive(Clone)]
pub enum Source {
    Default,
    Uid(String),
    /// Not a device: somebody calls `Fake::push`.
    Fake(Arc<Fake>),
}
/// An input for tests and for feeding recordings from elsewhere.
pub struct Fake {
    pub channels: u32,
    pub rate: f64,
    tap: Mutex<Option<Tap>>,
}
impl Fake {
    pub fn new(channels: u32, rate: f64) -> Arc<Fake> {
        Arc::new(Fake { channels, rate, tap: Mutex::new(None) })
    }
    /// Interleaved frames; the first was at the microphone at `host_ns`.
    pub fn push(&self, x: &[f32], host_ns: u64) {
        if let Some(t) = &mut *self.tap.lock() {
            t.push(x, host_ns)
        }
    }
    /// Somebody listens.
    pub fn open(&self) -> bool {
        self.tap.lock().is_some()
    }
}

/// Single-producer single-consumer samples.
struct Fifo {
    b: Box<[AtomicU32]>,
    w: AtomicU64,
    r: AtomicU64,
}
impl Fifo {
    fn new(n: usize) -> Fifo {
        Fifo { b: (0..n.next_power_of_two()).map(|_| AtomicU32::new(0)).collect(), w: AtomicU64::new(0), r: AtomicU64::new(0) }
    }
    /// All or nothing.
    fn push(&self, x: &[f32]) -> bool {
        let w = self.w.load(Relaxed);
        if w - self.r.load(Acquire) + x.len() as u64 > self.b.len() as u64 {
            return false;
        }
        let m = self.b.len() as u64 - 1;
        for (i, v) in x.iter().enumerate() {
            self.b[((w + i as u64) & m) as usize].store(v.to_bits(), Relaxed);
        }
        self.w.store(w + x.len() as u64, Release);
        true
    }
    fn drain(&self, out: &mut Vec<f32>) {
        let (r, w) = (self.r.load(Relaxed), self.w.load(Acquire));
        let m = self.b.len() as u64 - 1;
        out.extend((r..w).map(|i| f32::from_bits(self.b[(i & m) as usize].load(Relaxed))));
        self.r.store(w, Release);
    }
}
/// What the callback and the rest of the program share.
struct Shared {
    fifo: Fifo,
    /// Samples go into the file.
    armed: AtomicBool,
    /// Host time of the first recorded frame, frames so far, host time of the newest one.
    first: AtomicU64,
    frames: AtomicU64,
    newest: AtomicU64,
    /// Frames that were lost because nobody emptied the ring; the hole in front of sample `gap_at` is written as silence, so time stays right.
    lost: AtomicU64,
    gap_at: AtomicU64,
    gap: AtomicU64,
    clipped: AtomicU64,
    peak: [AtomicU32; 2],
    listen: Arc<Listen>,
}
impl Shared {
    /// Silence for what was lost behind everything that was in the ring.
    fn fill_gap(&self, buf: &mut Vec<f32>) {
        if self.gap.load(Acquire) > 0 && self.fifo.r.load(Relaxed) == self.gap_at.load(Relaxed) {
            let n = self.gap.swap(0, AcqRel) as usize;
            buf.resize(buf.len() + n, 0.0);
        }
    }
}
/// The callback's side: no locks, no allocation, no system calls.
struct Tap {
    sh: Arc<Shared>,
    channels: usize,
    rate: f64,
}
impl Tap {
    fn push(&mut self, x: &[f32], host: u64) {
        let sh = &*self.sh;
        let n = x.len() / self.channels;
        let mut pk = [0.0f32; 2];
        for f in x.chunks_exact(self.channels) {
            for (c, v) in f.iter().enumerate() {
                let p = &mut pk[c.min(1)];
                *p = p.max(v.abs());
            }
        }
        for (a, p) in sh.peak.iter().zip(pk) {
            a.fetch_max(p.to_bits(), Relaxed);
        }
        if pk[0].max(pk[1]) >= 0.999 {
            sh.clipped.fetch_add(1, Relaxed);
        }
        sh.listen.push_input(x, self.channels);
        sh.newest.store(host + (n as f64 * 1e9 / self.rate) as u64, Relaxed);
        if !sh.armed.load(Acquire) {
            return;
        }
        if sh.frames.load(Relaxed) == 0 {
            sh.first.store(host, Relaxed);
        }
        if sh.gap.load(Acquire) > 0 || !sh.fifo.push(x) {
            if sh.gap.load(Acquire) == 0 {
                sh.gap_at.store(sh.fifo.w.load(Relaxed), Relaxed);
            }
            sh.gap.fetch_add(x.len() as u64, AcqRel);
            sh.lost.fetch_add(n as u64, Relaxed);
        }
        sh.frames.fetch_add(n as u64, Release);
    }
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct InputState {
    pub device: String,
    pub channels: u32,
    pub rate: f64,
    /// Highest sample since the last look, linear.
    pub peak: [f32; 2],
    pub recording: bool,
    /// Seconds in the file so far.
    pub recorded: f64,
    pub lost: u64,
    /// Buffers that touched full scale.
    pub clipped: u64,
}
/// What a recording is when it has ended.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Recorded {
    pub path: PathBuf,
    pub frames: u64,
    pub rate: u32,
    pub channels: u32,
    /// Host time (ns) at which the first frame was at the microphone.
    pub host: u64,
    pub lost: u64,
    pub clipped: u64,
}
enum Dev {
    Core(Input),
    Fake(Arc<Fake>),
}
/// An open input: meters and monitoring at once, recording when it is told to.
pub struct Recorder {
    sh: Arc<Shared>,
    dev: Dev,
    pub name: String,
    pub channels: u32,
    pub rate: f64,
    file: Option<(PathBuf, std::thread::JoinHandle<Result<u64>>, Arc<AtomicBool>)>,
}
impl Recorder {
    pub fn open(src: &Source, listen: Arc<Listen>) -> Result<Recorder> {
        let make = |channels: u32, rate: f64| {
            Arc::new(Shared {
                fifo: Fifo::new((rate * 4.0) as usize * channels as usize),
                armed: AtomicBool::new(false),
                first: AtomicU64::new(0),
                frames: AtomicU64::new(0),
                newest: AtomicU64::new(0),
                lost: AtomicU64::new(0),
                gap_at: AtomicU64::new(0),
                gap: AtomicU64::new(0),
                clipped: AtomicU64::new(0),
                peak: [AtomicU32::new(0), AtomicU32::new(0)],
                listen: listen.clone(),
            })
        };
        let (sh, dev, name, channels, rate) = match src {
            Source::Fake(f) => {
                ensure!(f.channels > 0 && f.rate > 0.0, "a fake input without channels");
                let sh = make(f.channels, f.rate);
                *f.tap.lock() = Some(Tap { sh: sh.clone(), channels: f.channels as usize, rate: f.rate });
                (sh, Dev::Fake(f.clone()), "fake".to_string(), f.channels, f.rate)
            }
            src => {
                let uid = if let Source::Uid(u) = src { Some(u.as_str()) } else { None };
                let all = device::input::inputs();
                let i: InputInfo = all.into_iter().find(|i| uid.map_or(i.is_default, |u| i.uid == u)).context("that input device is not there")?;
                let (channels, rate) = (i.channels.clamp(1, 8), i.rate);
                let sh = make(channels, rate);
                let mut tap = Tap { sh: sh.clone(), channels: channels as usize, rate };
                let input = Input::open(uid, Box::new(move |x, host| tap.push(x, host)))?;
                (sh, Dev::Core(input), i.name, channels, rate)
            }
        };
        listen.set_input_rate(rate);
        Ok(Recorder { sh, dev, name, channels, rate, file: None })
    }
    /// The device is still there.
    pub fn alive(&self) -> bool {
        match &self.dev {
            Dev::Core(i) => i.alive(),
            Dev::Fake(_) => true,
        }
    }
    pub fn state(&self) -> InputState {
        let sh = &self.sh;
        InputState {
            device: self.name.clone(),
            channels: self.channels,
            rate: self.rate,
            peak: [0, 1].map(|i| f32::from_bits(sh.peak[i].swap(0, Relaxed))),
            recording: self.file.is_some(),
            recorded: sh.frames.load(Relaxed) as f64 / self.rate,
            lost: sh.lost.load(Relaxed),
            clipped: sh.clipped.load(Relaxed),
        }
    }
    /// Host time up to which the file has sound.
    pub fn reached(&self) -> u64 {
        self.sh.newest.load(Relaxed)
    }
    /// From now on everything goes into a new file at `path` (it must not exist).
    pub fn start(&mut self, path: &Path) -> Result<()> {
        ensure!(self.file.is_none(), "it is recording already");
        let mut w = SafeWav::create(path, self.rate.round() as u32, self.channels)?;
        let sh = self.sh.clone();
        // what is left from a recording before
        let mut old = vec![];
        sh.fifo.drain(&mut old);
        for a in [&sh.first, &sh.frames, &sh.lost, &sh.gap, &sh.clipped] {
            a.store(0, Relaxed);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let t = std::thread::Builder::new().name("audio-record".into()).spawn(move || -> Result<u64> {
            let mut buf = vec![];
            let mut round = 0u32;
            loop {
                let last = flag.load(Acquire);
                buf.clear();
                sh.fifo.drain(&mut buf);
                sh.fill_gap(&mut buf);
                w.write(&buf)?;
                round += 1;
                if round.is_multiple_of(50) {
                    w.settle()?;
                }
                if last && buf.is_empty() {
                    w.settle()?;
                    return Ok(w.frames());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })?;
        self.file = Some((path.to_path_buf(), t, stop));
        self.sh.armed.store(true, Release);
        Ok(())
    }
    /// Ends the file; what was recorded is in it when this returns.
    pub fn stop(&mut self) -> Result<Recorded> {
        self.sh.armed.store(false, Release);
        let (path, t, stop) = self.file.take().context("nothing is being recorded")?;
        stop.store(true, Release);
        let frames = t.join().map_err(|_| pn_base::anyhow!("the recorder failed"))?.with_context(|| format!("cannot write {}", path.display()))?;
        let sh = &self.sh;
        let lost = sh.lost.load(Relaxed);
        if lost > 0 {
            logw!("audio", "{lost} frames of the recording were lost");
        }
        Ok(Recorded { path, frames, rate: self.rate.round() as u32, channels: self.channels, host: sh.first.load(Relaxed), lost, clipped: sh.clipped.load(Relaxed) })
    }
    pub fn now() -> u64 {
        host_time_ns()
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        if let Dev::Fake(f) = &self.dev {
            *f.tap.lock() = None;
        }
        if self.file.is_some() {
            let _ = self.stop();
        }
    }
}

/// 32-bit float WAV whose header always tells what is in it; RF64 beyond 4 GB.
pub struct SafeWav {
    f: File,
    rate: u32,
    channels: u32,
    bytes: u64,
    out: Vec<u8>,
}
/// Bytes in front of the samples.
const HEAD: u64 = 80;
impl SafeWav {
    pub fn create(path: &Path, rate: u32, channels: u32) -> Result<SafeWav> {
        let f = File::options().write(true).create_new(true).open(path).with_context(|| format!("cannot make {}", path.display()))?;
        let mut w = SafeWav { f, rate, channels, bytes: 0, out: vec![] };
        w.header()?;
        Ok(w)
    }
    fn header(&mut self) -> Result<()> {
        let big = self.bytes + HEAD > u32::MAX as u64;
        let size = |n: u64| if big { u32::MAX } else { n as u32 };
        let align = self.channels * 4;
        let mut h: Vec<u8> = Vec::with_capacity(HEAD as usize);
        h.extend(if big { b"RF64" } else { b"RIFF" });
        h.extend(size(self.bytes + HEAD - 8).to_le_bytes());
        h.extend(b"WAVE");
        h.extend(if big { b"ds64" } else { b"JUNK" });
        h.extend(28u32.to_le_bytes());
        h.extend((self.bytes + HEAD - 8).to_le_bytes());
        h.extend(self.bytes.to_le_bytes());
        h.extend((self.bytes / align as u64).to_le_bytes());
        h.extend(0u32.to_le_bytes());
        h.extend(b"fmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(3u16.to_le_bytes());
        h.extend((self.channels as u16).to_le_bytes());
        h.extend(self.rate.to_le_bytes());
        h.extend((self.rate * align).to_le_bytes());
        h.extend((align as u16).to_le_bytes());
        h.extend(32u16.to_le_bytes());
        h.extend(b"data");
        h.extend(size(self.bytes).to_le_bytes());
        debug_assert_eq!(h.len() as u64, HEAD);
        self.f.seek(SeekFrom::Start(0))?;
        self.f.write_all(&h)?;
        self.f.seek(SeekFrom::Start(HEAD + self.bytes))?;
        Ok(())
    }
    pub fn write(&mut self, x: &[f32]) -> Result<()> {
        if x.is_empty() {
            return Ok(());
        }
        self.out.clear();
        self.out.extend(x.iter().flat_map(|v| v.to_le_bytes()));
        self.f.write_all(&self.out)?;
        self.bytes += self.out.len() as u64;
        Ok(())
    }
    /// The header tells what is there, on the disk.
    pub fn settle(&mut self) -> Result<()> {
        self.header()?;
        self.f.sync_data()?;
        Ok(())
    }
    pub fn frames(&self) -> u64 {
        self.bytes / (self.channels as u64 * 4)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-rec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn read(p: &Path) -> (u32, u32, Vec<f32>) {
        let b = std::fs::read(p).unwrap();
        let w = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        assert!(&b[..4] == b"RIFF" && &b[8..12] == b"WAVE" && &b[72..76] == b"data");
        assert_eq!(w(4) as usize + 8, HEAD as usize + w(76) as usize);
        let x = b[80..80 + w(76) as usize].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        (u16::from_le_bytes([b[58], b[59]]) as u32, w(60), x)
    }
    #[test]
    fn a_take_is_written_to_the_sample_with_its_time() {
        let d = dir("take");
        let fake = Fake::new(2, 48000.0);
        let mut r = Recorder::open(&Source::Fake(fake.clone()), Arc::default()).unwrap();
        let x: Vec<f32> = (0..48000 * 2).map(|i| (i as f32 * 0.37).sin() * 0.5).collect();
        // before the start nothing is kept, but the meter moves
        fake.push(&x[..2000], 5);
        assert!(r.state().peak[0] > 0.4 && r.state().recorded == 0.0);
        let p = d.join("a.wav");
        r.start(&p).unwrap();
        for (k, c) in x.chunks(960).enumerate() {
            fake.push(c, 1_000_000 + (k as u64 * 480 * 1_000_000_000) / 48000);
        }
        let t = r.stop().unwrap();
        assert_eq!((t.frames, t.host, t.lost, t.rate, t.channels), (48000, 1_000_000, 0, 48000, 2));
        assert_eq!(read(&p), (2, 48000, x.clone()));
        // a second take on the same input starts at its own first frame; a file is never overwritten
        let q = d.join("b.wav");
        assert!(r.start(&p).is_err());
        r.start(&q).unwrap();
        fake.push(&x[..64], 77);
        assert_eq!((r.stop().unwrap().host, read(&q).2), (77, x[..64].to_vec()));
        assert!(r.stop().is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_crash_leaves_a_whole_file() {
        let d = dir("crash");
        let p = d.join("a.wav");
        let mut w = SafeWav::create(&p, 44100, 1).unwrap();
        w.write(&[0.25; 1000]).unwrap();
        w.settle().unwrap();
        w.write(&[0.5; 500]).unwrap();
        // the program is gone here: the header tells of the first thousand, the rest is behind it
        std::mem::forget(w);
        assert_eq!(read(&p), (1, 44100, vec![0.25; 1000]));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_ring_that_nobody_empties_says_what_it_lost() {
        let sh = Arc::new(Shared {
            fifo: Fifo::new(1024),
            armed: AtomicBool::new(true),
            first: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            newest: AtomicU64::new(0),
            lost: AtomicU64::new(0),
            gap_at: AtomicU64::new(0),
            gap: AtomicU64::new(0),
            clipped: AtomicU64::new(0),
            peak: [AtomicU32::new(0), AtomicU32::new(0)],
            listen: Arc::default(),
        });
        let mut t = Tap { sh: sh.clone(), channels: 1, rate: 48000.0 };
        for k in 0..5 {
            t.push(&[1.0; 256], 1 + k);
        }
        assert_eq!((sh.frames.load(Relaxed), sh.lost.load(Relaxed), sh.first.load(Relaxed), sh.clipped.load(Relaxed)), (1280, 256, 1, 5));
        // the hole is as long as what was lost, and lies where it was
        let mut v = vec![];
        sh.fifo.drain(&mut v);
        sh.fill_gap(&mut v);
        t.push(&[0.5; 256], 9);
        sh.fifo.drain(&mut v);
        sh.fill_gap(&mut v);
        assert!(v.len() == 1536 && v[..1024].iter().all(|x| *x == 1.0) && v[1024..1280].iter().all(|x| *x == 0.0) && v[1280..].iter().all(|x| *x == 0.5));
    }
}
