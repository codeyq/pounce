//! Impulse responses: sound files that a convolution is made with, read once for everybody who uses them, in the background, at the rate of the mix.
use parking_lot::{Condvar, Mutex};
use pn_base::{Result, anyhow, ensure};
use pn_media::AudioAsset;
use pn_model::{Project, Sequence};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock, Weak};

/// Seconds of a response at most: a cathedral has twelve.
pub const LONGEST: f64 = 20.0;
/// The effect that is made with one.
pub const KIND: &str = "convolution";
/// Frames of a partition, and of the latency.
pub const PART: usize = 1024;
pub const BINS: usize = PART + 1;
/// Spectra of the partitions, `routes` after `routes`: (from side, to side).
pub struct Response {
    pub routes: Vec<(usize, usize)>,
    pub parts: usize,
    pub frames: usize,
    /// Route after route, partition after partition, real then imaginary.
    pub spectra: Vec<f32>,
    /// Level that makes noise as loud as it was: one over the energy of the louder side.
    pub level: f32,
}
impl Response {
    /// Interleaved samples: one channel goes to both sides, two are a side each, four are left to left, left to right, right to left, right to right.
    pub fn new(x: &[f32], channels: usize) -> Result<Response> {
        ensure!(channels > 0 && x.len() >= channels, "it has no sound");
        let routes = match channels {
            1 => vec![(0, 0), (1, 1)],
            4 => vec![(0, 0), (0, 1), (1, 0), (1, 1)],
            _ => vec![(0, 0), (1, 1)],
        };
        let side = |r: usize| if channels == 1 { 0 } else { r };
        // silence at the end is nobody's
        let frames = x.chunks(channels).rposition(|f| f.iter().any(|v| v.abs() > 1e-6)).map_or(1, |i| i + 1);
        let parts = frames.div_ceil(PART);
        let mut fft = crate::dsp::fft::RealFft::<f32>::new(PART * 2);
        let mut spectra = vec![0f32; routes.len() * parts * BINS * 2];
        let mut t = vec![0f32; PART * 2];
        for (r, _) in routes.iter().enumerate() {
            for p in 0..parts {
                t.fill(0.0);
                for (i, v) in t[..PART].iter_mut().enumerate() {
                    *v = x.get((p * PART + i) * channels + side(r)).copied().unwrap_or(0.0);
                }
                let at = (r * parts + p) * BINS * 2;
                let (re, im) = spectra[at..at + BINS * 2].split_at_mut(BINS);
                fft.forward(&t, re, im);
            }
        }
        let energy = |to: usize| -> f64 { routes.iter().enumerate().filter(|(_, r)| r.1 == to).map(|(r, _)| x.iter().skip(side(r)).step_by(channels).map(|v| (*v as f64).powi(2)).sum::<f64>()).sum() };
        let most = energy(0).max(energy(1));
        Ok(Response { routes, parts, frames, spectra, level: if most > 0.0 { (1.0 / most.sqrt()) as f32 } else { 0.0 } })
    }
}
/// A response that is there, is being read, or cannot be.
#[derive(Default)]
pub struct Slot {
    got: OnceLock<std::result::Result<Arc<Response>, String>>,
    lock: Mutex<()>,
    cv: Condvar,
}
impl Slot {
    pub fn get(&self) -> Option<&std::result::Result<Arc<Response>, String>> {
        self.got.get()
    }
    /// Nothing is chosen: there is nothing to wait for, and nothing wrong.
    fn none() -> Arc<Slot> {
        Arc::default()
    }
    pub fn wait(&self) {
        let mut g = self.lock.lock();
        while self.got.get().is_none() {
            self.cv.wait(&mut g);
        }
    }
}
/// Path, rate, size and date of the file.
type Key = (String, u32, u64, Option<std::time::SystemTime>);
fn slots() -> &'static Mutex<HashMap<Key, Weak<Slot>>> {
    static S: OnceLock<Mutex<HashMap<Key, Weak<Slot>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
/// Returns at once; it is read in the background as long as somebody keeps the slot.
pub fn get(path: &str, rate: u32) -> Arc<Slot> {
    if path.is_empty() {
        return Slot::none();
    }
    let meta = std::fs::metadata(path).ok();
    let key = (path.to_string(), rate, meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok()));
    let mut all = slots().lock();
    if let Some(s) = all.get(&key).and_then(Weak::upgrade) {
        return s;
    }
    all.retain(|_, s| s.strong_count() > 0);
    let slot = Arc::new(Slot::default());
    all.insert(key, Arc::downgrade(&slot));
    drop(all);
    let (s, path) = (slot.clone(), path.to_string());
    pn_base::sys::spawn("pounce.ir", pn_base::sys::Qos::UserInitiated, move || {
        let r = read(&path, rate).map(Arc::new).map_err(|e| format!("{e:#}"));
        let _g = s.lock.lock();
        let _ = s.got.set(r);
        s.cv.notify_all();
    });
    slot
}
/// What a response must be; the sound of it at this rate.
pub fn open(path: &str, rate: u32) -> Result<Arc<dyn AudioAsset>> {
    let a = pn_media::open_audio(Path::new(path), 0, rate)?;
    let secs = a.frames() as f64 / rate as f64;
    ensure!(secs <= LONGEST, "an impulse response has at most {LONGEST} seconds, this has {secs:.1}");
    ensure!(matches!(a.channels(), 1 | 2 | 4), "an impulse response has one, two or four channels, this has {}", a.channels());
    ensure!(a.frames() > 0, "it has no sound");
    Ok(a)
}
fn read(path: &str, rate: u32) -> Result<Response> {
    let a = open(path, rate).map_err(|e| anyhow!("the impulse response {}: {e:#}", pn_base::file_name(path)))?;
    a.wait_ready(a.frames())?;
    let ch = a.channels() as usize;
    let mut x = vec![0f32; a.frames() as usize * ch];
    a.read(0, &mut x);
    Response::new(&x, ch)
}
/// Paths of the responses that sound in a timeline, in those inside of it too.
pub fn used(p: &Project, s: &Sequence) -> Vec<String> {
    fn walk(p: &Project, s: &Sequence, depth: u8, out: &mut Vec<String>) {
        let mut see = |fx: &[pn_model::Effect]| {
            for e in fx.iter().filter(|e| e.enabled && e.kind == KIND) {
                let path = e.params.text("ir").to_string();
                if !path.is_empty() && !out.contains(&path) {
                    out.push(path)
                }
            }
        };
        see(&s.master_fx);
        s.buses.iter().for_each(|b| see(&b.afx));
        for t in &s.audio {
            see(&t.afx);
            t.clips.iter().for_each(|c| see(&c.afx));
        }
        if depth < 8 {
            for c in s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.is_nested()) {
                if let Some(q) = p.seq(c.sequence) {
                    walk(p, q, depth + 1, out)
                }
            }
        }
    }
    let mut out = vec![];
    walk(p, s, 0, &mut out);
    out
}
/// Reads what a timeline sounds with, and waits for it (renders). Keep what comes as long as it is rendered.
pub fn settle(p: &Project, s: &Sequence, rate: u32) -> Vec<Arc<Slot>> {
    let v: Vec<Arc<Slot>> = used(p, s).iter().map(|f| get(f, rate)).collect();
    v.iter().for_each(|s| s.wait());
    v
}
