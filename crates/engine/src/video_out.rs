//! The picture and the sound of the viewer at the output of a video card (hw-video-io): 10 bits, what the codes mean (SDR, PQ or HLG) with every frame, sound, fields. It is on
//! until it is ended, the device fails or Pounce ends; nothing of it is kept, and it never begins by itself.
//!
//! The card sets the pace: a frame is made when one before it was taken. What is shown at that moment is what the viewer showed a moment ago, so that its sound is there
//! as well. Playback waits for none of it. Nothing runs while it is off.
use crate::live::{self, Call, call};
use crate::playback::{Playback, ViewerFrame};
use crate::sound::Sound;
use parking_lot::Mutex;
use pn_audio::device::host_time_ns;
use pn_base::{Context, FrameRate, Result, bail, ensure, logw, sys};
use pn_color::Transfer;
use pn_gpu::gpu;
pub use pn_media::video_out::{Device, Fields, Mode, Plugin, allow, devices, folder, plugins};
use pn_media::video_out::{CHANNELS, Card, Memory, SLOTS, Told};
use pn_model::{ProjectRef, Sequence};
use pn_render::video_out::{Feed, Moment, Wire, space_of};
use pn_render::viewer::ViewerParams;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Status {
    pub device: String,
    pub name: String,
    pub format: String,
    #[serde(skip)]
    pub size: (u32, u32),
    /// "sdr", "pq", "hlg": what the display is told.
    pub signal: String,
    /// The device cannot tell the display of it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub signal_not_told: bool,
    pub full_range: bool,
    pub sound_channels: u32,
    pub frames: u64,
    /// The device had to show a frame for longer.
    pub late: u64,
    pub seconds: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}
#[derive(Default)]
struct Counts {
    over: AtomicBool,
    frames: AtomicU64,
    late: AtomicU64,
    /// H.273 of the last one.
    transfer: AtomicU64,
    error: Mutex<String>,
}
struct Running {
    device: Device,
    mode: Mode,
    full: bool,
    channels: u32,
    counts: Arc<Counts>,
    since: Instant,
    threads: Vec<std::thread::JoinHandle<()>>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.counts.over.store(true, Release);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
pub struct VideoOut {
    play: [Arc<Playback>; 2],
    sound: Arc<Sound>,
    on: Mutex<Option<Running>>,
    /// The window shows the source side.
    source: Arc<AtomicBool>,
    on_change: Call,
}
impl VideoOut {
    pub fn new(play: [Arc<Playback>; 2], sound: Arc<Sound>) -> VideoOut {
        VideoOut { play, sound, on: Mutex::default(), source: Arc::default(), on_change: Call::default() }
    }
    /// Called when it begins or ends.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.on_change.lock() = Some(Arc::new(f))
    }
    /// So large the pictures are that go out; none: it is off.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.on.lock().as_ref().filter(|r| !r.counts.over.load(Relaxed)).map(|r| (r.mode.width, r.mode.height))
    }
    /// The side of the viewer that the window shows.
    pub fn shows(&self, source: bool) {
        self.source.store(source, Relaxed)
    }
    /// Begins on a device, in place of what was on. `full`: the whole range of codes instead of video levels.
    pub fn start(&self, d: &Device, mode: Mode, full: bool) -> Result<()> {
        // (nobody who asks how it stands waits for it to end)
        let was = self.on.lock().take();
        drop(was);
        let card = Card::open(d, mode)?;
        let counts: Arc<Counts> = Arc::default();
        counts.transfer.store(1, Relaxed);
        let (memory, channels) = (card.memory.clone(), card.channels);
        let (free_tx, free) = mpsc::channel();
        let (ready, taken) = mpsc::sync_channel::<(usize, Told)>(SLOTS);
        (0..SLOTS).for_each(|i| _ = free_tx.send(i));
        let c = counts.clone();
        let writer = sys::spawn("pounce.video_out.write", sys::Qos::UserInteractive, move || write(card, &taken, &free_tx, &c));
        let of = Of { play: self.play.clone(), sound: self.sound.clone(), source: self.source.clone(), mode, full, channels };
        let c = counts.clone();
        let maker = sys::spawn("pounce.video_out", sys::Qos::UserInteractive, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&of, &memory, &free, &ready, &c))).unwrap_or_else(|_| Err(pn_base::anyhow!("internal error (see log)")));
            if let Err(e) = r {
                failed(&c, &e)
            }
        });
        *self.on.lock() = Some(Running { device: d.clone(), mode, full, channels, counts, since: Instant::now(), threads: vec![maker, writer] });
        call(&self.on_change);
        Ok(())
    }
    /// Ends it: the device is closed when this returns. False: it was off.
    pub fn stop(&self) -> bool {
        let was = self.on.lock().take();
        let any = was.is_some();
        drop(was);
        if any {
            call(&self.on_change)
        }
        any
    }
    pub fn status(&self) -> Option<Status> {
        self.on.lock().as_ref().map(|r| {
            let transfer = r.counts.transfer.load(Relaxed);
            Status {
                device: r.device.key(),
                name: r.device.name.clone(),
                format: r.mode.name(),
                size: (r.mode.width, r.mode.height),
                signal: match transfer { 16 => "pq", 18 => "hlg", _ => "sdr" }.into(),
                signal_not_told: transfer == 16 && !r.device.pq || transfer == 18 && !r.device.hlg,
                full_range: r.full,
                sound_channels: r.channels,
                frames: r.counts.frames.load(Relaxed),
                late: r.counts.late.load(Relaxed),
                seconds: r.since.elapsed().as_secs(),
                error: r.counts.error.lock().clone(),
            }
        })
    }
}
fn failed(c: &Counts, e: &pn_base::AnyError) {
    logw!("video_out", "{e:#}");
    let mut s = c.error.lock();
    if s.is_empty() {
        *s = format!("{e:#}")
    }
}
/// The format of a device that a timeline is shown in: one that is named (1080p25; without the rate: at that of the timeline), else the one that fits it best.
pub fn choose(d: &Device, seq: Option<&Sequence>, format: &str) -> Result<Mode> {
    let want = format.trim().to_lowercase();
    let rate = seq.map_or(FrameRate::new(25, 1), |s| s.rate);
    let ratio = |m: &Mode| { let k = m.moments().fps() / rate.fps(); (k, (k - k.round()).abs() < 1e-4 && k > 0.5) };
    // how well its rate serves: the same, the same as segments, fields at the rate of the timeline, a multiple, another
    let by_rate = |m: &Mode| match ratio(m) {
        (k, true) if k < 1.5 => match m.fields { Fields::Progressive => 0.0, Fields::Segmented => 1.0, _ => 2.0 },
        (k, true) => if m.fields == Fields::Progressive { 3.0 + k / 100.0 } else { 4.0 + k / 100.0 },
        (k, false) => 10.0 + k.ln().abs(),
    };
    let (w, h) = seq.map_or((1920, 1080), |s| (s.width, s.height));
    let by_size = |m: &Mode| {
        let k = (m.width as f64 * m.height as f64 / (w.max(1) as f64 * h.max(1) as f64)).ln();
        if k < 0.0 { 0.2 - k } else { k }
    };
    let best = |v: &mut dyn Iterator<Item = &Mode>| v.min_by(|a, b| (by_rate(a) + 0.1 * by_size(a)).total_cmp(&(by_rate(b) + 0.1 * by_size(b)))).copied();
    if want.is_empty() || want == "auto" {
        return best(&mut d.modes.iter()).with_context(|| format!("{} has no formats", d.name));
    }
    let named = d.modes.iter().find(|m| m.name() == want).copied();
    let lines = |m: &&Mode| ["p", "i", "psf"].iter().any(|k| want.ends_with(k) && m.name().strip_prefix(&*want).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())));
    match named.or_else(|| best(&mut d.modes.iter().filter(lines))) {
        Some(m) => Ok(m),
        None => bail!("{} has no format '{format}'; it has: {}", d.name, d.modes.iter().map(Mode::name).collect::<Vec<_>>().join(", ")),
    }
}
/// What an output looks at.
struct Of {
    play: [Arc<Playback>; 2],
    sound: Arc<Sound>,
    source: Arc<AtomicBool>,
    mode: Mode,
    full: bool,
    channels: u32,
}
/// Gives frames to the card, one after the other; the card says when the next one is due.
fn write(mut card: Card, taken: &mpsc::Receiver<(usize, Told)>, free: &mpsc::Sender<usize>, c: &Counts) {
    while !c.over.load(Acquire) {
        let (slot, told) = match taken.recv_timeout(Duration::from_millis(50)) {
            Ok(x) => x,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        match card.write(slot, &told) {
            Ok(late) => {
                c.frames.fetch_add(1, Relaxed);
                c.late.fetch_add(late as u64, Relaxed);
                let _ = free.send(slot);
            }
            Err(e) => {
                failed(c, &e);
                c.over.store(true, Release)
            }
        }
    }
    card.close()
}
// ------------------------------------------------------------------ what is seen
type Seen = (u64, Arc<ViewerFrame>, ProjectRef);
/// Pictures of the viewer as they were shown, and the one that goes out now.
struct Eye {
    next: VecDeque<Seen>,
    now: Option<Seen>,
    last: u64,
    /// So far ahead of its time a picture is taken, ns: such that the times at which pictures come lie in the middle between two at which they are taken.
    lead: f64,
    /// Where they come between two of them, as a mean on the circle.
    when: [f64; 2],
}
/// Pictures that wait at most; the oldest go.
const MOST: usize = 8;
impl Eye {
    fn look(&mut self, of: &Of) {
        let p = match of.play.iter().find(|p| p.is_playing()) {
            Some(p) => p,
            None => &of.play[of.source.load(Relaxed) as usize],
        };
        if Arc::ptr_eq(p, &of.play[0]) {
            let (w, h) = (of.mode.width, of.mode.height);
            p.seen_elsewhere(|s| live::within(s, (w, h)))
        }
        let f = if p.is_playing() && p.unasked(live::HIDDEN) { p.due() } else { p.on_screen() };
        let Some(f) = f.filter(|f| f.serial != self.last || self.now.as_ref().is_some_and(|n| n.1.seq != f.seq && self.next.is_empty())) else { return };
        if self.now.as_ref().into_iter().chain(&self.next).any(|x| Arc::ptr_eq(&x.1, &f)) {
            return;
        }
        self.last = f.serial;
        let at = match f.shown.load(Relaxed) {
            0 => host_time_ns(),
            t => t,
        };
        self.next.push_back((at, f, p.project()));
        while self.next.len() > MOST {
            self.next.pop_front();
        }
    }
    /// A picture came so long ago, in what pictures or moments are apart. Where pictures come at the pace of the output, though unevenly (a display shows them at its own refresh), each moment has its own.
    fn keep_time(&mut self, ago: f64, every: f64) {
        let (s, c) = (ago.rem_euclid(1.0) * std::f64::consts::TAU).sin_cos();
        self.when = [0.9 * self.when[0] + 0.1 * c, 0.9 * self.when[1] + 0.1 * s];
        // (at another pace they come anywhere)
        if self.when[0].hypot(self.when[1]) < 0.4 {
            return;
        }
        let want = (0.5 - self.when[1].atan2(self.when[0]) / std::f64::consts::TAU) * every;
        let want = want + ((self.lead - want) / every).round() * every;
        self.lead += 0.1 * (want - self.lead);
        if self.lead < -0.25 * every {
            self.lead += every
        } else if self.lead > 1.25 * every {
            self.lead -= every
        }
    }
    /// Pictures a second of the timeline that is shown.
    fn rate(&self) -> Option<FrameRate> {
        let (_, f, p) = self.next.front().or(self.now.as_ref())?;
        p.seq(f.seq).map(|s| s.rate)
    }
    /// The picture of a moment (host time, ns), one of moments that are `every` ns apart.
    fn at(&mut self, t: f64, every: f64) -> Option<Seen> {
        while let Some(x) = self.next.front() {
            let ahead = t + self.lead - x.0 as f64;
            if ahead < 0.0 {
                break;
            }
            let ago = t - x.0 as f64;
            // (of a timeline that is faster than the output, several pictures come between two moments: the place of each among them is what is kept)
            let apart = self.rate().map_or(every, |r| (1e9 / r.fps()).min(every));
            self.keep_time(ago / apart, apart);
            self.now = self.next.pop_front()
        }
        self.now.clone()
    }
}
// ------------------------------------------------------------------ what is heard
const RATE: f64 = 48_000.0;
/// The sound of the output of this Mac with the times at which it is heard.
#[derive(Default)]
struct Ear {
    from: Option<u64>,
    /// Host time of the first sample of `all`, ns.
    first: f64,
    all: VecDeque<[f32; 2]>,
    /// The sample at which the next frame begins.
    next: i64,
    buf: Vec<[f32; 2]>,
}
impl Ear {
    fn hear(&mut self, s: &Sound) {
        let Some(p) = s.opened() else { return };
        let (from, host) = p.taken(self.from.unwrap_or(u64::MAX), &mut self.buf);
        self.from = Some(from);
        if self.buf.is_empty() {
            return;
        }
        let expected = self.first + self.all.len() as f64 / RATE * 1e9;
        // (the place was put elsewhere, or it stood still)
        if self.all.is_empty() || (host as f64 - expected).abs() > 30e6 {
            self.all.clear();
            (self.first, self.next) = (host as f64, i64::MIN)
        }
        self.all.extend(self.buf.drain(..))
    }
    /// `n` samples from a moment on; silence where nothing was heard. They go on where the last ones ended, as long as that is the moment: clocks that run apart a little
    /// are brought together a sample at a time.
    fn take(&mut self, t: f64, n: usize) -> Vec<[f32; 2]> {
        let want = ((t - self.first) / 1e9 * RATE).round() as i64;
        let off = want.saturating_sub(self.next);
        // `more`: so many samples more than the frame is long are put into it, evenly
        let (from, more) = if self.next == i64::MIN || off.abs() > 480 { (want, 0) } else { (self.next, if off.abs() > 48 { off.signum() } else { 0 }) };
        let sample = |i: i64| usize::try_from(i).ok().and_then(|i| self.all.get(i)).copied().unwrap_or_default();
        let out = (0..n).map(|k| {
            let at = k as f64 * (n as i64 + more) as f64 / n as f64;
            let (a, b, x) = (sample(from + at as i64), sample(from + at as i64 + 1), at.fract() as f32);
            [a[0] + (b[0] - a[0]) * x, a[1] + (b[1] - a[1]) * x]
        }).collect();
        let end = from + n as i64 + more;
        let done = end.clamp(0, self.all.len() as i64);
        // (a second stays, for a moment that comes again)
        let cut = (done - RATE as i64).max(0);
        self.all.drain(..cut as usize);
        self.first += cut as f64 / RATE * 1e9;
        self.next = end - cut;
        out
    }
}
/// Samples of frame `n` of frames at `r`: of 30000/1001 four times 1602 or 1601 and so on, and after every second as many as there are.
fn samples(n: u64, r: FrameRate) -> usize {
    let upto = |n: u64| (n as u128 * 48_000 * r.den as u128 / r.num as u128) as u64;
    (upto(n + 1) - upto(n)) as usize
}
/// Hours, minutes, seconds and frames of the timecode of a frame.
fn timecode(s: &Sequence, frame: i64) -> Option<([i32; 4], bool)> {
    let (n, drop) = crate::job::start_timecode(s, frame, s.rate)?;
    let t = s.rate.timecode(n, drop);
    let v: Vec<i32> = t.split([':', ';']).filter_map(|x| x.parse().ok()).collect();
    Some((v.try_into().ok()?, drop))
}
/// Makes frames for the card as it asks for them.
fn make(of: &Of, memory: &Memory, free: &mpsc::Receiver<usize>, ready: &mpsc::SyncSender<(usize, Told)>, c: &Counts) -> Result<()> {
    let m = of.mode;
    let frame = 1e9 / m.rate.fps();
    let mut eye = Eye { next: VecDeque::new(), now: None, last: u64::MAX, lead: 0.25 * frame, when: [0.0; 2] };
    let mut ear = Ear::default();
    let mut feed = Feed::default();
    let slots: Vec<_> = (0..SLOTS).map(|i| memory.texture(i)).collect::<Result<_>>()?;
    let black = gpu().main.texture_from(2, 2, pn_gpu::fmt::RGBA16F, &[0u8; 32]);
    let mut t = 0.0;
    let mut n = 0u64;
    while !c.over.load(Acquire) {
        eye.look(of);
        ear.hear(&of.sound);
        let slot = match free.recv_timeout(Duration::from_millis(2)) {
            Ok(s) => s,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        // the time of the viewer that this frame shows: a frame after the last one, and slowly to where it should be (clocks run apart), or at once when that is far
        let should = host_time_ns() as f64 - 1.5 * frame;
        t += frame;
        let off = should - t;
        t = if n < SLOTS as u64 || off.abs() > 2.0 * frame { should } else { t + 0.02 * off };
        // two fields are two moments, unless the output has a whole frame for every picture of the timeline
        let whole = !m.fields.two() || eye.rate().is_some_and(|r| { let k = m.rate.fps() / r.fps(); k > 0.5 && (k - k.round()).abs() < 1e-3 });
        let every = if whole { frame } else { frame / 2.0 };
        let a = eye.at(t, every);
        let b = if whole { a.clone() } else { eye.at(t + every, every) };
        let first = a.as_ref().or(b.as_ref());
        let settings = first.map(|(_, f, p)| { let s = p.seq(f.seq); (s.map(|s| p.color_of(s).into_owned()).unwrap_or_else(|| p.color.clone()), s.cloned(), f.frame, f.peak) });
        let place = |x: &Option<Seen>| match x {
            Some((_, f, p)) => {
                let wide = live::shape(f, p) / m.pixel();
                let rect = ViewerParams::fit(((wide * 10_000.0) as u32, 10_000), [0.0, 0.0, m.width as f32, m.height as f32], 1.0, [0.0; 2]);
                Moment { tex: f.tex.clone(), space: pn_color::space(&f.out_space), rect }
            }
            None => Moment { tex: black.clone(), space: space_of(pn_color::space("")), rect: [0.0, 0.0, m.width as f32, m.height as f32] },
        };
        let (a, b) = (place(&a), place(&b));
        let space = space_of(a.space);
        let hdr = matches!(space.tf, Transfer::Pq | Transfer::Hlg);
        let wire = Wire { width: m.width, height: m.height, space, matrix: if hdr { 9 } else if m.sd() { 6 } else { 1 }, full: of.full };
        let lut = first.map(|x| x.2.color.output_lut.clone()).filter(|l| !l.is_empty()).and_then(|l| pn_render::luts::LutStore::global().soon(&l, || ())).and_then(Result::ok);
        // (two fields of different spaces, as the timeline changes: the first one)
        let b = if b.space == a.space { b } else { a.clone() };
        let lines = if m.fields == Fields::LowerFirst { [&b, &a] } else { [&a, &b] };
        let q = &gpu().main;
        let mut cmd = q.cmd("video_out");
        feed.draw(&mut cmd, q, lines, lut.as_ref(), &wire, n as u32, &slots[slot])?;
        ensure!(cmd.commit().wait()?.ok, "the GPU could not draw the picture");
        let count = samples(n, m.rate);
        let heard = if of.channels > 0 { ear.take(t, count) } else { vec![] };
        let whole = |v: f32| (v.clamp(-1.0, 1.0) as f64 * i32::MAX as f64).round() as i32;
        let sound: Vec<[i32; CHANNELS as usize]> = heard.iter().map(|x| x.map(whole)).collect();
        let mut told = Told { number: n, samples: memory.sound(slot, &sound), primaries: if hdr { 9 } else { 1 }, transfer: match space.tf { Transfer::Pq => 16, Transfer::Hlg => 18, _ => 1 }, matrix: wire.matrix as u32, full_range: of.full, ..Default::default() };
        if let Some((color, seq, at, peak)) = settings {
            if space.tf == Transfer::Pq {
                let [r, g, b] = pn_media::MasterDisplay::default().primaries();
                told.mastering = [r, g, b, [0.3127, 0.3290]].concat().iter().map(|v| *v as f32).collect::<Vec<_>>().try_into().unwrap_or_default();
                let peak = if peak > 0.0 { peak } else { color.peak_nits as f32 };
                told.luminance = [peak, 0.0001];
                // (as a render says it before it has measured)
                told.light = [peak, peak * 0.4]
            }
            if let Some((v, drop)) = seq.and_then(|s| timecode(&s, at)) {
                (told.timecode, told.drop_frame) = (Some(v), drop)
            }
        }
        c.transfer.store(told.transfer as u64, Relaxed);
        if ready.send((slot, told)).is_err() {
            break;
        }
        n += 1
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_have_the_samples_that_they_are_long() {
        assert!((0..100).all(|n| samples(n, FrameRate::new(25, 1)) == 1920));
        let ntsc: Vec<usize> = (0..5).map(|n| samples(n, FrameRate::new(30000, 1001))).collect();
        assert_eq!((ntsc.iter().sum::<usize>(), ntsc.iter().all(|n| (1601..=1602).contains(n))), (8008, true), "{ntsc:?}");
        assert_eq!((0..24000).map(|n| samples(n, FrameRate::new(24000, 1001))).sum::<usize>(), 48_048_000);
    }
    #[test]
    fn a_timeline_has_the_format_that_fits_it() {
        let m = |width, height, num, den, fields| Mode { width, height, rate: FrameRate::new(num, den), fields };
        use Fields::*;
        let modes = vec![m(1920, 1080, 25, 1, Progressive), m(1920, 1080, 25, 1, UpperFirst), m(1920, 1080, 24000, 1001, Segmented), m(1920, 1080, 30000, 1001, UpperFirst), m(1920, 1080, 50, 1, Progressive), m(3840, 2160, 25, 1, Progressive), m(1280, 720, 50, 1, Progressive)];
        let d = Device { plugin: "x.dylib".into(), id: "1".into(), name: "Card".into(), modes, channels: 2, pq: true, hlg: true };
        let of = |w, h, num, den, f: &str| { let s = Sequence { width: w, height: h, rate: FrameRate::new(num, den), ..Default::default() }; choose(&d, Some(&s), f).map(|m| m.name()).map_err(|e| e.to_string()) };
        assert_eq!(of(1920, 1080, 25, 1, "").unwrap(), "1080p25");
        assert_eq!(of(3840, 2160, 25, 1, "auto").unwrap(), "2160p25");
        assert_eq!(of(1920, 1080, 24000, 1001, "").unwrap(), "1080psf23.98");
        assert_eq!(of(1920, 1080, 50, 1, "").unwrap(), "1080p50");
        assert_eq!(of(1280, 720, 50, 1, "").unwrap(), "720p50");
        // fields where nothing else has the rate
        assert_eq!(of(1920, 1080, 60000, 1001, "").unwrap(), "1080i59.94");
        assert_eq!(of(1920, 1080, 25, 1, "1080i50").unwrap(), "1080i50");
        assert_eq!(of(1920, 1080, 25, 1, "2160P").unwrap(), "2160p25");
        assert!(of(1920, 1080, 25, 1, "1080p30").unwrap_err().contains("1080p25, 1080i50"));
    }
    /// Pictures that come at the rate of the output, or at twice of it, go out one after the other, whatever the moment they come at and though they come unevenly.
    #[test]
    fn pictures_go_out_one_after_the_other() {
        for (apart, step) in [(40e6, 1), (20e6, 2)] {
            let every = 40e6;
            for phase in 0..20 {
                let mut p = pn_model::Project::default();
                let seq = p.add_sequence(Sequence { rate: FrameRate::new((1e9 / apart) as i32, 1), ..Default::default() });
                let p: ProjectRef = Arc::new(p);
                let mut eye = Eye { next: VecDeque::new(), now: None, last: 0, lead: 0.5 * every, when: [0.0; 2] };
                let tex = gpu().main.texture(2, 2, pn_gpu::fmt::RGBA16F);
                let mut shown = vec![];
                let mut came = 0u64;
                for n in 0..200u64 {
                    let t = n as f64 * every + 1e9;
                    // what came until now: up to 16 ms late (a display of 60 Hz), of the faster ones up to 8 (of 120 Hz)
                    loop {
                        let late = if step == 1 { ((came * 7919) % 17) as f64 * 1e6 } else { ((came * 7919) % 9) as f64 * 1e6 };
                        let at = 1e9 + phase as f64 * 2e6 + came as f64 * apart + late - 30e6;
                        if at > t {
                            break;
                        }
                        let mut f = ViewerFrame::of(tex.clone(), came as i64);
                        f.seq = seq;
                        eye.next.push_back((at as u64, Arc::new(f), p.clone()));
                        came += 1
                    }
                    if let Some(x) = eye.at(t - 1.5 * every, every) {
                        shown.push(x.1.frame)
                    }
                }
                // (after it has found its place)
                let tail = &shown[shown.len() - 100..];
                assert!(tail.windows(2).all(|w| w[1] == w[0] + step), "{apart} {phase}: {tail:?}");
            }
        }
    }
}
