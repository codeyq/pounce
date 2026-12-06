//! Recording from an input device. The device callback only copies into a ring; a thread writes a WAV file whose header is right at every
//! moment (a crash loses at most a second). Where the first sample belongs in time is known to the sample: the device says at which host
//! time it was at the microphone, and the player knows which timeline position was heard at that time.
use crate::device::input::{Input, InputInfo};
use crate::device::{self, host_time_ns};
use crate::dsp::resample;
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
    /// Who else listens (a chase of LTC).
    ear: Mutex<Option<Box<dyn FnMut(&[f32], u64) + Send>>>,
}
impl Fake {
    pub fn new(channels: u32, rate: f64) -> Arc<Fake> {
        Arc::new(Fake { channels, rate, tap: Mutex::new(None), ear: Mutex::new(None) })
    }
    /// Interleaved frames; the first was at the microphone at `host_ns`.
    pub fn push(&self, x: &[f32], host_ns: u64) {
        if let Some(t) = &mut *self.tap.lock() {
            t.push(x, host_ns)
        }
        if let Some(e) = &mut *self.ear.lock() {
            e(x, host_ns)
        }
    }
    /// What comes is also had here, as the callback of a device has it; None: no more.
    pub fn listen(&self, ear: Option<Box<dyn FnMut(&[f32], u64) + Send>>) {
        *self.ear.lock() = ear
    }
    /// Somebody else listens.
    pub fn heard(&self) -> bool {
        self.ear.lock().is_some()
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
    /// Odd while the three above are written: they are read together.
    turn: AtomicU64,
    /// Frames that were lost because nobody emptied the ring; the hole in front of sample `gap_at` is written as silence, so time stays right.
    lost: AtomicU64,
    gap_at: AtomicU64,
    gap: AtomicU64,
    clipped: AtomicU64,
    peak: [AtomicU32; 2],
    listen: Arc<Listen>,
    /// The file goes by the host's clock (`Recorder::by_host`).
    by_host: AtomicBool,
}
impl Shared {
    /// The device's clock against the host's: so many frames had come, and the last of them ended at this host time, since the first.
    fn clock(&self) -> Option<(u64, u64)> {
        for _ in 0..8 {
            let t = self.turn.load(Acquire);
            let (first, n, end) = (self.first.load(Acquire), self.frames.load(Acquire), self.newest.load(Acquire));
            if t.is_multiple_of(2) && n > 0 && self.turn.load(Acquire) == t {
                return Some((n, end.saturating_sub(first)));
            }
            std::thread::yield_now()
        }
        None
    }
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
        let end = host + (n as f64 * 1e9 / self.rate) as u64;
        if !sh.armed.load(Acquire) {
            sh.newest.store(end, Relaxed);
            return;
        }
        sh.turn.fetch_add(1, AcqRel);
        let put = |x: &[f32]| {
            let full = sh.gap.load(Acquire) > 0 || !sh.fifo.push(x);
            if full {
                if sh.gap.load(Acquire) == 0 {
                    sh.gap_at.store(sh.fifo.w.load(Relaxed), Relaxed);
                }
                sh.gap.fetch_add(x.len() as u64, AcqRel);
            }
            full
        };
        let mut missed = 0;
        if sh.frames.load(Relaxed) == 0 {
            sh.first.store(host, Relaxed);
        } else if sh.by_host.load(Relaxed) {
            // the device has missed a moment (a hub that hiccups): that is silence in the file, and what follows lies where it was said. (What is less is its clock.)
            let hole = host.saturating_sub(sh.newest.load(Relaxed));
            if hole > 10_000_000 && self.channels <= 1024 {
                missed = ((hole as f64 * 1e-9).min(600.0) * self.rate).round() as usize;
                const NONE: [f32; 1024] = [0.0; 1024];
                let mut left = missed * self.channels;
                while left > 0 {
                    let k = left.min(NONE.len() / self.channels * self.channels);
                    left -= k;
                    if put(&NONE[..k]) {
                        sh.gap.fetch_add(left as u64, AcqRel);
                        break;
                    }
                }
            }
        }
        if put(x) {
            sh.lost.fetch_add(n as u64, Relaxed);
        }
        sh.newest.store(end, Release);
        sh.frames.fetch_add((n + missed) as u64, Release);
        sh.turn.fetch_add(1, AcqRel);
    }
}
/// A device has a clock of its own: 48000 of its frames are a second and a little. What is recorded beside pictures and other devices is written as the host's
/// clock goes, so that all of it stays together however long it is: a little more or less of the sound is made where a millisecond has come apart.
struct Follow {
    channels: usize,
    rate: f64,
    /// What came, channel by channel, from frame `base` on.
    x: Vec<Vec<f32>>,
    base: i64,
    /// The frame that is written next, and how many were.
    pos: f64,
    out: u64,
    /// It has come apart once: from then on it is followed.
    on: bool,
    apart: f64,
}
impl Follow {
    /// Seconds in which what is apart is made up for: nobody hears a change of pitch of a few millionths.
    const MAKES_UP: f64 = 1.0;
    fn new(channels: usize, rate: f64) -> Follow {
        resample::warm_up();
        let before = resample::reach(1.0);
        Follow { channels, rate, x: vec![vec![0.0; before as usize]; channels], base: -before, pos: 0.0, out: 0, on: false, apart: 0.0 }
    }
    /// `clock`: `Shared::clock`. `last`: nothing comes any more.
    fn push(&mut self, x: &[f32], clock: Option<(u64, u64)>, last: bool, out: &mut Vec<f32>) {
        for f in x.chunks_exact(self.channels) {
            self.x.iter_mut().zip(f).for_each(|(c, v)| c.push(*v))
        }
        let have = self.base + self.x[0].len() as i64;
        if let Some((n, ns)) = clock {
            // frames of the file that belong to all that came, and those that it will have
            let due = ns as f64 * 1e-9 * self.rate - (n as i64 - have) as f64;
            let apart = due - (self.out as f64 + have as f64 - self.pos);
            self.apart += (apart - self.apart) * 0.05;
            self.on |= self.apart.abs() > 0.001 * self.rate
        }
        let step = if self.on { (1.0 - self.apart / (self.rate * Self::MAKES_UP)).clamp(0.98, 1.02) } else { 1.0 };
        let reach = resample::reach(1.0);
        if last {
            self.x.iter_mut().for_each(|c| c.resize(c.len() + reach as usize + 1, 0.0))
        }
        let end = self.base + self.x[0].len() as i64 - reach;
        while self.pos < end.min(have) as f64 {
            let at = self.pos.floor() as i64;
            if self.on {
                for c in (0..self.channels).step_by(2) {
                    let d = (c + 1).min(self.channels - 1);
                    let v = resample::sample(&self.x[c], &self.x[d], self.base, self.pos, 1.0);
                    out.push(v[0]);
                    if d > c {
                        out.push(v[1])
                    }
                }
            } else {
                out.extend(self.x.iter().map(|c| c[(at - self.base) as usize]))
            }
            self.pos += step;
            self.out += 1
        }
        let gone = (self.pos.floor() as i64 - reach - self.base).max(0) as usize;
        if gone > 4096 {
            self.x.iter_mut().for_each(|c| drop(c.drain(..gone)));
            self.base += gone as i64
        }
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
    /// Why nothing more could be written (the disk is full, or gone), empty: it was ended. What is in the file is whole.
    pub broke: String,
}
/// What the thread that writes has done: frames that the file tells of, where it lies (its folder may be elsewhere by now), and what went wrong.
type Wrote = (u64, Option<PathBuf>, Option<pn_base::AnyError>);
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
    file: Option<(PathBuf, std::thread::JoinHandle<Wrote>, Arc<AtomicBool>)>,
    /// The file goes by the host's clock (`Follow`), not by the device's.
    pub by_host: bool,
}
impl Recorder {
    pub fn open(src: &Source, listen: Arc<Listen>) -> Result<Recorder> {
        let make = |channels: u32, rate: f64| {
            Arc::new(Shared {
                by_host: AtomicBool::new(false),
                fifo: Fifo::new((rate * 4.0) as usize * channels as usize),
                armed: AtomicBool::new(false),
                first: AtomicU64::new(0),
                frames: AtomicU64::new(0),
                newest: AtomicU64::new(0),
                turn: AtomicU64::new(0),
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
        Ok(Recorder { sh, dev, name, channels, rate, file: None, by_host: false })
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
    /// Nothing is written any more, though nobody has ended it: `stop` says why.
    pub fn broke(&self) -> bool {
        self.file.as_ref().is_some_and(|f| f.1.is_finished())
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
        sh.by_host.store(self.by_host, Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let mut follow = self.by_host.then(|| Follow::new(self.channels as usize, self.rate.round()));
        let t = std::thread::Builder::new().name("audio-record".into()).spawn(move || -> Wrote {
            let (mut buf, mut made) = (vec![], vec![]);
            let mut round = 0u32;
            let mut turn = |w: &mut SafeWav| -> Result<bool> {
                let last = flag.load(Acquire);
                buf.clear();
                sh.fifo.drain(&mut buf);
                sh.fill_gap(&mut buf);
                match &mut follow {
                    Some(f) => {
                        made.clear();
                        f.push(&buf, sh.clock(), last && buf.is_empty(), &mut made);
                        w.write(&made)?
                    }
                    None => w.write(&buf)?,
                }
                round += 1;
                if round.is_multiple_of(50) {
                    w.settle()?;
                }
                if last && buf.is_empty() {
                    w.settle()?;
                }
                Ok(last && buf.is_empty())
            };
            loop {
                let (frames, broke) = match turn(&mut w) {
                    Ok(true) => (w.frames(), None),
                    Ok(false) => {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    Err(e) => (w.give_up(), Some(e)),
                };
                return (frames, pn_base::sys::path_of(&w.f), broke);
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
        let (frames, at, broke) = t.join().map_err(|_| pn_base::anyhow!("the recorder failed"))?;
        // (nothing of it is in the file)
        let broke = match broke {
            Some(e) if frames == 0 => return Err(e.context(format!("cannot write {}", path.display()))),
            b => b.map_or(String::new(), |e| format!("cannot write {}: {e:#}", path.display())),
        };
        let path = if path.exists() { path } else { at.unwrap_or(path) };
        let sh = &self.sh;
        let lost = sh.lost.load(Relaxed);
        if lost > 0 {
            logw!("audio", "{lost} frames of the recording were lost");
        }
        Ok(Recorded { path, frames, rate: self.rate.round() as u32, channels: self.channels, host: sh.first.load(Relaxed), lost, clipped: sh.clipped.load(Relaxed), broke })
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
    path: PathBuf,
    rate: u32,
    channels: u32,
    bytes: u64,
    /// What the header in the file tells of.
    told: u64,
    out: Vec<u8>,
}
impl Drop for SafeWav {
    fn drop(&mut self) {
        // (whoever does not want it removes this file, and no other one that has its name)
        pn_base::output::made(&self.path, &self.f)
    }
}
/// Bytes in front of the samples.
const HEAD: u64 = 80;
impl SafeWav {
    pub fn create(path: &Path, rate: u32, channels: u32) -> Result<SafeWav> {
        let f = File::options().write(true).create_new(true).open(path).with_context(|| format!("cannot make {}", path.display()))?;
        let mut w = SafeWav { f, path: path.into(), rate, channels, bytes: 0, told: 0, out: vec![] };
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
        self.told = self.bytes;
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
    /// The disk takes no more: the file ends behind the last frame that got there, and its header tells of it, or of what it told before. Frames that it has now.
    fn give_up(&mut self) -> u64 {
        let align = self.channels as u64 * 4;
        if let Ok(m) = self.f.metadata() {
            // (a piece that did not go got there in part)
            self.bytes = m.len().saturating_sub(HEAD).clamp(self.bytes, self.bytes + self.out.len() as u64) / align * align
        }
        let _ = self.f.set_len(HEAD + self.bytes);
        if let Err(e) = self.settle() {
            logw!("audio", "{}: {e:#}", self.path.display())
        }
        self.told / align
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
    /// A device whose clock is 300 millionths fast (and one that is slow): by the host's clock its file is as long as it took, what was spoken lies where it was, and
    /// a tone is as clean as before. One that goes as the host does is written as it came.
    #[test]
    fn the_file_goes_by_the_clock_of_the_host() {
        for (fast, ppm) in [(1.0003, 300.0), (0.9997, -300.0), (1.0, 0.0)] {
            let mut f = Follow::new(2, 48000.0);
            let real = 48000.0 * fast;
            let (mut n, mut y, mut x) = (0u64, vec![], vec![]);
            let tone = |i: u64| (i as f64 / real * 997.0 * std::f64::consts::TAU).sin() as f32 * 0.5;
            while n < (40.0 * real) as u64 {
                x.clear();
                x.extend((n..n + 960).flat_map(|i| [tone(i), if i % 48000 == 0 { 1.0 } else { 0.0 }]));
                n += 960;
                f.push(&x, Some((n, (n as f64 / real * 1e9) as u64)), false, &mut y);
            }
            f.push(&[], None, true, &mut y);
            let long = y.len() as f64 / 2.0;
            let want = n as f64 / fast;
            assert!((long - want).abs() < 60.0, "{ppm}: {long} frames for {want}");
            if ppm == 0.0 {
                assert_eq!(long, n as f64);
                assert!(y.chunks(2).enumerate().all(|(i, f)| f[0] == tone(i as u64)), "as it came");
                continue;
            }
            // the click of every second of the device's clock, where it was by the host's
            let clicks: Vec<usize> = y.chunks(2).enumerate().filter(|(_, f)| f[1] > 0.4).map(|x| x.0).collect();
            let worst = (2..38).map(|k| { let at = k as f64 * 48000.0 / fast; clicks.iter().map(|c| (*c as f64 - at).abs()).fold(f64::MAX, f64::min) }).fold(0.0, f64::max);
            assert!(worst < 70.0, "{ppm}: {worst} frames beside");
            // after it has settled: a tone of the same pitch as the room's, 80 dB above what it is not
            let part: Vec<f64> = (30 * 48000..31 * 48000).map(|i| y[2 * i] as f64).collect();
            let w = 997.0 / 48000.0 * std::f64::consts::TAU;
            let (s, c) = part.iter().enumerate().fold((0.0, 0.0), |a, (i, v)| (a.0 + v * (w * i as f64).sin(), a.1 + v * (w * i as f64).cos()));
            let (s, c) = (s / 24000.0, c / 24000.0);
            let rest = part.iter().enumerate().map(|(i, v)| (v - s * (w * i as f64).sin() - c * (w * i as f64).cos()).powi(2)).sum::<f64>() / 48000.0;
            let snr = 10.0 * ((s * s + c * c) / 2.0 / rest).log10();
            assert!(snr > 60.0, "{ppm}: {snr} dB");
        }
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
    /// The disk takes not even the header any more: what it told before is what there is.
    #[test]
    fn what_the_header_does_not_tell_is_not_there() {
        let d = dir("told");
        let p = d.join("a.wav");
        let mut w = SafeWav::create(&p, 48000, 1).unwrap();
        w.write(&[0.25; 1000]).unwrap();
        w.settle().unwrap();
        w.write(&[0.5; 500]).unwrap();
        w.f = File::open(&p).unwrap();
        assert!(w.write(&[0.5; 10]).is_err());
        assert_eq!((w.give_up(), read(&p)), (1000, (1, 48000, vec![0.25; 1000])));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_ring_that_nobody_empties_says_what_it_lost() {
        let sh = Arc::new(Shared {
                by_host: AtomicBool::new(false),
            fifo: Fifo::new(1024),
            armed: AtomicBool::new(true),
            first: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            newest: AtomicU64::new(0),
            turn: AtomicU64::new(0),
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
