//! Chasing time code that comes in (aud-chase): a channel of an input carries LTC, or a MIDI device sends MIDI time code; while the code holds, the playhead
//! follows it with an offset (it plays from where the code is, and goes there again when it is more than a frame away), runs on through drop-outs for the
//! freewheel, and stops when the code has been gone for longer. LTC is read where the sound comes in, without a lock or an allocation (`pn_audio::chase`);
//! MIDI time code where the listener of MIDI hands it over (`MidiIn`), before anything else reads its bytes. A thread steers the transport from what they
//! say. MIDI time code also goes out, locked to the transport (`Chaser::send_mtc`).
use crate::playback::Playback;
use parking_lot::Mutex;
use pn_audio::chase::{Chase, State};
use pn_audio::device::host_time_ns;
use pn_audio::device::input::{Input, inputs};
use pn_audio::ltc::{Reader, drop_counts, halved, per_day};
use pn_audio::mtc;
use pn_audio::record::Fake;
use pn_base::{Context, FrameRate, Result, Time, anyhow, ensure};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::time::Duration;

/// Where the code comes from.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Ltc,
    Mtc,
}
/// How it chases.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Of the input, from 1.
    pub channel: u32,
    /// Frames of the timeline added to what the code says.
    pub offset: i64,
    /// Frames that it runs on without code.
    pub freewheel: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { channel: 1, offset: 0, freewheel: 15.0 }
    }
}
/// What is seen of it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Seen {
    pub state: State,
    /// The frame of the words that the code says now (offset added), when it holds.
    pub frame: Option<f64>,
    /// Words a second that come.
    pub speed: f64,
    /// Times that the playhead was sent where the code is.
    pub located: u64,
    /// The code says a time that the timeline does not have: nothing plays.
    pub outside: bool,
    pub source: Source,
    /// The input or MIDI device that it listens to ("": the system's input).
    pub device: String,
    /// What comes cannot be followed (another rate than the timeline's).
    pub problem: String,
}
/// What the side of the sound and the steering thread share.
struct Sh {
    state: AtomicU8,
    /// Frame of the words (offset added), and the host time at which it is that.
    frame: AtomicU64,
    host: AtomicU64,
    speed: AtomicU64,
    located: AtomicU64,
    outside: AtomicBool,
    stop: AtomicBool,
    /// Full frames of MIDI time code: the frame (offset added) and how many came.
    locate: AtomicU64,
    locates: AtomicU64,
    /// 1: the code comes at another rate than the timeline counts.
    problem: AtomicU8,
}
impl Sh {
    fn new() -> Sh {
        Sh {
            state: AtomicU8::new(0),
            frame: AtomicU64::new(0),
            host: AtomicU64::new(0),
            speed: AtomicU64::new(0),
            located: AtomicU64::new(0),
            outside: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            locate: AtomicU64::new(0),
            locates: AtomicU64::new(0),
            problem: AtomicU8::new(0),
        }
    }
    /// Where the line is at host time `host`, as both sides say it.
    fn put(&self, chase: &Chase, p: Option<pn_audio::chase::Position>, host: u64) {
        let fps = chase.rate().fps();
        match p {
            Some(p) => {
                self.frame.store(p.frame.to_bits(), Release);
                self.speed.store((p.speed * fps).to_bits(), Release);
                self.host.store(host, Release);
            }
            None => self.speed.store(0f64.to_bits(), Release),
        }
        let s = match chase.state() {
            State::Off => 0,
            State::Locking => 1,
            State::Locked => 2,
            State::Freewheel => 3,
        };
        self.state.store(s, Release);
    }
    fn seen(&self) -> Seen {
        let state = match self.state.load(Acquire) {
            1 => State::Locking,
            2 => State::Locked,
            3 => State::Freewheel,
            _ => State::Off,
        };
        let now = host_time_ns();
        let (f, h, v) = (f64::from_bits(self.frame.load(Acquire)), self.host.load(Acquire), f64::from_bits(self.speed.load(Acquire)));
        let held = matches!(state, State::Locked | State::Freewheel);
        Seen {
            state,
            frame: held.then(|| f + (now as f64 - h as f64) * 1e-9 * v),
            speed: v,
            located: self.located.load(Acquire),
            outside: self.outside.load(Acquire),
            problem: if self.problem.load(Acquire) == 1 { "the code comes at another rate than this timeline counts".into() } else { String::new() },
            ..Seen::default()
        }
    }
}
/// Whether the words count the frames of the timeline: one that says more frames than its seconds have, or a second that ends with another one, twice (a single
/// one was read wrong).
#[derive(Default)]
struct Counts {
    /// The last word: its second of the day, its frame, when it was.
    last: Option<(u32, u8, f64)>,
    odd: u32,
}
impl Counts {
    /// They are those of `rate`, as far as is known.
    fn word(&mut self, w: &pn_audio::ltc::Found, rate: FrameRate) -> bool {
        let (n, x) = (rate.nominal() as u8, w.word);
        let sec = x.hours as u32 * 3600 + x.minutes as u32 * 60 + x.seconds as u32;
        let next = self.last.filter(|l| !w.backwards && (w.at - l.2) < 120.0 * w.bit && (l.0 + 1) % 86_400 == sec && x.frames == 0);
        match next {
            _ if x.frames >= n => self.odd += 1,
            Some(l) if l.1 + 1 == n => self.odd = 0,
            Some(_) => self.odd += 1,
            None => {}
        }
        self.last = Some((sec, x.frames, w.at));
        self.odd < 2
    }
}
/// The side of the sound: reads words of one channel and says where the code is, at the host time of the end of every block.
pub struct Ear {
    reader: Reader,
    chase: Chase,
    channel: usize,
    channels: usize,
    rate: f64,
    one: Vec<f32>,
    samples: i64,
    counts: Counts,
    sh: Arc<Sh>,
}
impl Ear {
    /// Interleaved frames of all channels; the first one came in at `host`.
    pub fn push(&mut self, x: &[f32], host: u64) {
        let n = x.len() / self.channels.max(1);
        let (Ear { reader, chase, one, channel, channels, counts, sh, .. }, mut at) = (&mut *self, 0);
        let rate = chase.rate();
        let (channel, channels) = (*channel, *channels);
        while at < n {
            let k = (n - at).min(one.len());
            for (i, v) in one[..k].iter_mut().enumerate() {
                *v = x[(at + i) * channels + channel]
            }
            // (code of another rate is not followed, and said, as it is of MIDI time code)
            reader.push(&one[..k], &mut |f| {
                let good = counts.word(&f, rate);
                sh.problem.store(!good as u8, Release);
                if good {
                    chase.word(&f)
                }
            });
            at += k;
        }
        self.samples += n as i64;
        let p = self.chase.at(self.samples as f64);
        self.sh.put(&self.chase, p, host + (n as f64 * 1e9 / self.rate) as u64);
    }
}
/// The clock of the line of MIDI time code: microseconds of the host clock.
const CLOCK: f64 = 1e6;
/// MIDI time code that comes in. The listener of MIDI hands every packet of every device here first (`bytes`); one device at a time is chased.
#[derive(Default)]
pub struct MidiIn {
    on: AtomicBool,
    ear: Mutex<Option<MtcEar>>,
}
struct MtcEar {
    device: String,
    reader: mtc::Reader,
    chase: Chase,
    /// The rate and drop frame that the timeline counts.
    want: (FrameRate, bool),
    origin: u64,
    sh: Arc<Sh>,
}
impl MidiIn {
    /// A packet of a MIDI device that came at host time `host` (ns). True when it was time code and nothing else, which nothing else reads.
    pub fn bytes(&self, device: &str, b: &[u8], host: u64) -> bool {
        if self.on.load(Acquire)
            && let Some(e) = self.ear.lock().as_mut().filter(|e| e.device == device)
        {
            e.push(b, host)
        }
        mtc::only_time_code(b)
    }
    /// The device that is chased.
    pub fn device(&self) -> Option<String> {
        self.ear.lock().as_ref().map(|e| e.device.clone())
    }
    /// Where the code is now, for the steering thread.
    fn tick(&self, now: u64) {
        if let Some(e) = self.ear.lock().as_mut() {
            let t = now.saturating_sub(e.origin) as f64 * 1e-9 * CLOCK;
            let p = e.chase.at(t);
            e.sh.put(&e.chase, p, now);
        }
    }
}
impl MtcEar {
    fn push(&mut self, b: &[u8], host: u64) {
        let at = host.saturating_sub(self.origin) as f64 * 1e-9;
        let MtcEar { reader, chase, want, sh, .. } = self;
        let per = CLOCK / chase.rate().fps();
        reader.push(b, at, &mut |h| {
            // (MIDI time code says 24, 25, 30 or 30 drop frame; the pictures beside it say 23.976 and 29.97)
            if (h.rate.nominal(), h.drop) != (want.0.nominal(), want.1) {
                sh.problem.store(1, Release);
                return;
            }
            sh.problem.store(0, Release);
            if h.located {
                sh.locate.store((h.frame as f64 + chase.offset).to_bits(), Release);
                sh.locates.fetch_add(1, AcqRel);
            } else {
                chase.frame(h.frame, h.at * CLOCK, h.backwards, per, at * CLOCK)
            }
        });
    }
}
/// Chases one input or MIDI device at a time, and sends MIDI time code to one device.
#[derive(Default)]
pub struct Chaser {
    running: Mutex<Option<Running>>,
    midi: Arc<MidiIn>,
    sending: Mutex<Option<Sending>>,
    /// Something is chased or sent: what the window looks at every frame.
    busy: AtomicU8,
    /// The agent that has opened the input, "" = none.
    by: Mutex<String>,
}
struct Running {
    sh: Arc<Sh>,
    _input: Option<Input>,
    fake: Option<Arc<Fake>>,
    steer: Option<std::thread::JoinHandle<()>>,
    source: Source,
    device: String,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.sh.stop.store(true, Release);
        if let Some(f) = &self.fake {
            f.listen(None)
        }
        if let Some(t) = self.steer.take() {
            let _ = t.join();
        }
    }
}
impl Chaser {
    /// Chases the code on a channel of an input device ("": the system's), or of the stand-in input of tests. The timeline's rate says what the code
    /// counts (above 30 frames a second a word is a pair of frames).
    pub fn start(&self, pb: Arc<Playback>, s: &Settings, device: &str, fake: Option<Arc<Fake>>) -> Result<()> {
        if let Some(f) = fake {
            let mut ear = self.begin(pb, s, None, f.channels, f.rate, device)?.context("no ear")?;
            f.listen(Some(Box::new(move |x, host| ear.push(x, host))));
            if let Some(r) = self.running.lock().as_mut() {
                r.fake = Some(f)
            }
            return Ok(());
        }
        let all = inputs();
        let i = all
            .into_iter()
            .find(|i| if device.is_empty() { i.is_default } else { i.uid == device || i.name == device })
            .with_context(|| format!("there is no input device '{device}'"))?;
        let uid = (!device.is_empty()).then_some(i.uid.as_str());
        self.begin(pb, s, Some(uid), i.channels, i.rate, device).map(drop)
    }
    /// The same of sound that somebody feeds (`Ear::push`), of `channels` at `rate`: a test, or another program.
    pub fn start_fed(&self, pb: Arc<Playback>, s: &Settings, channels: u32, rate: f64) -> Result<Ear> {
        self.begin(pb, s, None, channels, rate, "")?.context("no ear")
    }
    /// The rate of the words of a timeline, and whether they drop frames.
    fn words(q: &pn_model::Sequence) -> (FrameRate, bool) {
        let words = if q.rate.nominal() > 30 { halved(q.rate) } else { q.rate };
        (words, q.drop_frame && drop_counts(words))
    }
    fn settle(s: &Settings, q: &pn_model::Sequence, chase: &mut Chase) -> Result<()> {
        ensure!((0.0..=250.0).contains(&s.freewheel), "freewheel is 0 to 250 frames, not {}", s.freewheel);
        let words = chase.rate();
        // the offset is of frames of the timeline, the line of words
        chase.offset = s.offset as f64 * words.fps() / q.rate.fps();
        chase.freewheel = s.freewheel * words.fps() / q.rate.fps();
        Ok(())
    }
    /// Chases MIDI time code of a MIDI device, as the listener of MIDI hands it over (`midi_in`).
    pub fn start_mtc(&self, pb: Arc<Playback>, s: &Settings, device: &str) -> Result<()> {
        let q = pb.sequence().ok_or_else(|| anyhow!("there is no timeline to chase with"))?;
        let (words, drop) = Self::words(&q);
        ensure!(mtc::rate_code(words, drop).is_some(), "MIDI time code counts 24, 25, 29.97 and 30 frames a second (and pairs of twice as many): {} has none", q.rate);
        ensure!(!device.trim().is_empty(), "device is required: the MIDI device that sends the code (device op=list)");
        let mut chase = Chase::new(words, CLOCK as u32).every(2.0);
        Self::settle(s, &q, &mut chase)?;
        self.stop();
        let sh = Arc::new(Sh::new());
        *self.midi.ear.lock() = Some(MtcEar { device: device.into(), reader: mtc::Reader::new(Some(words)), chase, want: (words, drop), origin: host_time_ns(), sh: sh.clone() });
        self.midi.on.store(true, Release);
        let steer = {
            let (sh, pb, midi) = (sh.clone(), pb.clone(), self.midi.clone());
            std::thread::Builder::new().name("chase".into()).spawn(move || steer(&sh, &pb, words, Some(&midi))).ok()
        };
        *self.running.lock() = Some(Running { sh, _input: None, fake: None, steer, source: Source::Mtc, device: device.into() });
        self.busy.fetch_or(1, AcqRel);
        Ok(())
    }
    /// Where the listener of MIDI hands every packet first.
    pub fn midi_in(&self) -> Arc<MidiIn> {
        self.midi.clone()
    }
    fn begin(&self, pb: Arc<Playback>, s: &Settings, device: Option<Option<&str>>, channels: u32, rate: f64, name: &str) -> Result<Option<Ear>> {
        let q = pb.sequence().ok_or_else(|| anyhow!("there is no timeline to chase with"))?;
        let (words, _) = Self::words(&q);
        ensure!(s.channel >= 1 && s.channel <= channels.max(1), "channel {}: the input has channels 1 to {channels}", s.channel);
        let mut chase = Chase::new(words, rate.round() as u32);
        Self::settle(s, &q, &mut chase)?;
        self.stop();
        let sh = Arc::new(Sh::new());
        let ear = Ear {
            reader: Reader::new(rate.round() as u32),
            chase,
            channel: s.channel as usize - 1,
            channels: channels.max(1) as usize,
            rate,
            one: vec![0.0; 8192],
            samples: 0,
            counts: Counts::default(),
            sh: sh.clone(),
        };
        let (input, ear) = match device {
            Some(uid) => {
                let mut e = ear;
                (Some(Input::open(uid, Box::new(move |x, host| e.push(x, host)))?), None)
            }
            None => (None, Some(ear)),
        };
        let steer = {
            let (sh, pb) = (sh.clone(), pb.clone());
            std::thread::Builder::new().name("chase".into()).spawn(move || steer(&sh, &pb, words, None)).ok()
        };
        *self.running.lock() = Some(Running { sh, _input: input, fake: None, steer, source: Source::Ltc, device: name.into() });
        self.busy.fetch_or(1, AcqRel);
        Ok(ear)
    }
    /// Something is chased or sent (one atomic).
    pub fn busy(&self) -> bool {
        self.busy.load(Acquire) != 0
    }
    /// Who has opened the input that is listened to: an agent, or "".
    pub fn opened_by(&self, agent: &str) {
        *self.by.lock() = agent.into()
    }
    /// The agent that listens to an input at this moment, "" = none.
    pub fn agent(&self) -> String {
        if self.busy.load(Acquire) & 1 == 0 { String::new() } else { self.by.lock().clone() }
    }
    pub fn stop(&self) {
        self.by.lock().clear();
        self.busy.fetch_and(!1, AcqRel);
        self.midi.on.store(false, Release);
        let r = self.running.lock().take();
        drop(r);
        self.midi.ear.lock().take();
    }
    pub fn seen(&self) -> Option<Seen> {
        self.running.lock().as_ref().map(|r| Seen { source: r.source, device: r.device.clone(), ..r.sh.seen() })
    }
    /// Sends MIDI time code through `out`, locked to the transport: quarter frames while it plays (in their order backwards), a full frame where it
    /// rests or jumps to. `device` is what it is said to go to.
    pub fn send_mtc(&self, pb: Arc<Playback>, device: &str, out: Box<dyn Fn(&[u8]) -> bool + Send>) -> Result<()> {
        let q = pb.sequence().ok_or_else(|| anyhow!("there is no timeline to send the time of"))?;
        let (words, drop) = Self::words(&q);
        ensure!(mtc::rate_code(words, drop).is_some(), "MIDI time code counts 24, 25, 29.97 and 30 frames a second (and pairs of twice as many): {} has none", q.rate);
        self.stop_sending();
        let sh = Arc::new(Sent { device: device.into(), ..Sent::default() });
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (sh, stop) = (sh.clone(), stop.clone());
            std::thread::Builder::new().name("mtc".into()).spawn(move || send(&pb, &*out, &sh, &stop))?
        };
        *self.sending.lock() = Some(Sending { sh, stop, thread: Some(thread) });
        self.busy.fetch_or(2, AcqRel);
        Ok(())
    }
    pub fn stop_sending(&self) {
        self.busy.fetch_and(!2, AcqRel);
        self.sending.lock().take();
    }
    /// What goes out.
    pub fn sent(&self) -> Option<SentSeen> {
        self.sending.lock().as_ref().map(|s| s.sh.seen())
    }
}
/// MIDI time code that goes out.
struct Sending {
    sh: Arc<Sent>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Sending {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
#[derive(Default)]
struct Sent {
    device: String,
    quarters: AtomicU64,
    fulls: AtomicU64,
    /// 1: the device does not take it, 2: the timeline's rate has no MIDI time code.
    problem: AtomicU8,
}
/// What is seen of what goes out.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct SentSeen {
    pub device: String,
    pub quarter_frames: u64,
    pub full_frames: u64,
    pub problem: String,
}
impl Sent {
    fn seen(&self) -> SentSeen {
        let problem = match self.problem.load(Acquire) {
            1 => "the device does not take it (it is gone, or MIDI devices were switched off)",
            2 => "the rate of this timeline has no MIDI time code",
            _ => "",
        };
        SentSeen { device: self.device.clone(), quarter_frames: self.quarters.load(Acquire), full_frames: self.fulls.load(Acquire), problem: problem.into() }
    }
}
/// Quarter frame `k` of the code (four a frame from midnight, the eight of a time in two frames that begin with an even one).
fn quarter(k: i64, words: FrameRate, drop: bool) -> [u8; 2] {
    let f = k.div_euclid(4);
    let pair = f - f.rem_euclid(2);
    mtc::quarter_frame(pair.rem_euclid(per_day(words, drop)), (k - 4 * pair) as u8, words, drop)
}
/// Sends until it is stopped: what the transport does, a quarter of a frame at a time.
fn send(pb: &Arc<Playback>, out: &dyn Fn(&[u8]) -> bool, sh: &Sent, stop: &AtomicBool) {
    // the last quarter frame sent while it plays; the last frame told while it rests
    let (mut last, mut told): (Option<i64>, Option<i64>) = (None, None);
    let put = |b: &[u8], full: bool| {
        let ok = out(b);
        sh.problem.store(if ok { 0 } else { 1 }, Release);
        (if full { &sh.fulls } else { &sh.quarters }).fetch_add(ok as u64, AcqRel);
    };
    while !stop.load(Acquire) {
        let Some(q) = pb.sequence() else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        let (words, drop) = Chaser::words(&q);
        if mtc::rate_code(words, drop).is_none() {
            sh.problem.store(2, Release);
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let day = per_day(words, drop);
        let (playing, speed) = (pb.is_playing(), pb.state().speed);
        // frames of the code from midnight, as the transport is heard now
        let x = (q.start_tc + pb.position()).secs() * words.fps();
        let k = (x * 4.0 + 1e-6).floor() as i64;
        if playing {
            match last {
                Some(l) if k > l && k - l <= 8 && speed > 0.0 => (l + 1..=k).for_each(|j| put(&quarter(j, words, drop), false)),
                // backwards a quarter frame goes when it is left
                Some(l) if k < l && l - k <= 8 && speed < 0.0 => (k + 1..=l).rev().for_each(|j| put(&quarter(j, words, drop), false)),
                Some(l) if k == l => {}
                _ => put(&mtc::full_frame((x + 1e-6).floor() as i64 % day, words, drop), true),
            }
            (last, told) = (Some(k), None);
        } else {
            let f = (x + 1e-6).floor() as i64;
            if told != Some(f) {
                put(&mtc::full_frame(f.rem_euclid(day), words, drop), true);
                told = Some(f)
            }
            last = None;
        }
        // until the next quarter, a little before it
        let wait = if playing { ((k + 1) as f64 / 4.0 - x).abs() / words.fps() / speed.abs().max(0.01) } else { 0.005 };
        std::thread::sleep(Duration::from_secs_f64((wait * 0.5).clamp(0.0002, 0.005)));
    }
}
/// Where the playhead belongs for a frame of the words: its time on the timeline.
/// A timeline that goes over midnight goes on there, and so does the code, which begins again.
fn place(q: &pn_model::Sequence, words: FrameRate, frame: f64) -> Time {
    let t = Time::from_secs(frame / words.fps()) - q.start_tc;
    let day = Time::from_secs(per_day(words, q.drop_frame) as f64 / words.fps());
    let on = |t: Time| t >= Time::ZERO && t <= q.duration();
    [t, t + day, t - day].into_iter().find(|t| on(*t)).unwrap_or(t)
}
/// Where the transport is sent so that it stands where the code is. Between being sent and being heard it loses a little, and how much is the output's matter:
/// what it stands beside the code is measured when it has settled, and made up for the next time that it is sent.
#[derive(Default)]
struct Aim {
    /// Seconds ahead of the code that it is sent.
    lead: f64,
    sent: Option<std::time::Instant>,
    /// Seconds that the code is ahead, the last of them last.
    seen: Vec<f64>,
    /// How often it was brought nearer since it was sent somewhere else.
    nearer: u32,
}
impl Aim {
    /// Until what it loses is over.
    const SETTLES: Duration = Duration::from_millis(150);
    /// So many looks (10 ms each) say where it stands: one of them says more of the machine's load.
    const LOOKS: usize = 7;
    /// The code is so many seconds ahead of what is heard: where the transport has to go, if anywhere.
    fn look(&mut self, ahead: f64, fps: f64) -> bool {
        // another place altogether: at once
        if ahead.abs() > 0.5 && self.sent.is_none_or(|s| s.elapsed() > Self::SETTLES) {
            self.nearer = 0;
            return true;
        }
        if self.sent.is_some_and(|s| s.elapsed() < Self::SETTLES) {
            return false;
        }
        self.seen.push(ahead);
        if self.seen.len() < Self::LOOKS {
            return false;
        }
        let mut v = self.seen.clone();
        v.sort_by(f64::total_cmp);
        let stands = v[v.len() / 2];
        self.seen.remove(0);
        // a third of a frame is made up for while it is new here, then a frame
        if stands.abs() * fps <= if self.nearer < 3 { 0.33 } else { 1.0 } {
            self.nearer = 3;
            return false;
        }
        self.nearer = if self.nearer >= 3 { 0 } else { self.nearer + 1 };
        self.lead = (self.lead + stands).clamp(-0.5, 0.5);
        true
    }
    fn sent(&mut self) {
        self.sent = Some(std::time::Instant::now());
        self.seen.clear()
    }
}
fn steer(sh: &Sh, pb: &Arc<Playback>, words: FrameRate, midi: Option<&MidiIn>) {
    let mut aim = Aim::default();
    // (whether it was the code that started what plays)
    let mut ours = false;
    let mut locates = 0;
    while !sh.stop.load(Acquire) {
        std::thread::sleep(Duration::from_millis(10));
        if let Some(m) = midi {
            m.tick(host_time_ns())
        }
        let Some(q) = pb.sequence() else { continue };
        let seen = sh.seen();
        // a full frame while no code runs: the playhead goes there and rests
        let n = sh.locates.load(Acquire);
        if n != locates {
            locates = n;
            let t = place(&q, words, f64::from_bits(sh.locate.load(Acquire)));
            if !matches!(seen.state, State::Locked | State::Freewheel) && t >= Time::ZERO && t <= q.duration() {
                if ours && pb.is_playing() {
                    pb.pause();
                    ours = false;
                }
                pb.seek(t, false);
                sh.located.fetch_add(1, AcqRel);
            }
        }
        let t = seen.frame.filter(|_| seen.state != State::Off).map(|f| place(&q, words, f));
        let outside = t.is_some_and(|t| t < Time::ZERO || t > q.duration());
        sh.outside.store(outside, Release);
        match t.filter(|_| !outside) {
            Some(t) => {
                if !pb.is_playing() || aim.look((t - pb.position()).secs(), q.rate.fps()) {
                    pb.seek_fine((t + Time::from_secs(aim.lead)).clamp(Time::ZERO, q.duration()), false);
                    if !pb.is_playing() {
                        pb.play(1.0);
                    }
                    aim.sent();
                    sh.located.fetch_add(1, AcqRel);
                }
                ours = true;
            }
            _ if ours && pb.is_playing() => {
                pb.pause();
                ours = false;
            }
            _ => {}
        }
    }
    if ours && pb.is_playing() {
        pb.pause()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use pn_audio::ltc::Writer;
    use pn_model::*;

    /// What an output loses is made up for, and then the transport is left alone: a frame beside is too much, and half a frame is no reason to send it again.
    #[test]
    fn the_transport_is_sent_where_the_code_will_be() {
        let mut a = Aim::default();
        // an output that loses 30 ms each time that it is sent somewhere
        let (lost, fps) = (0.030, 25.0);
        let mut off = lost;
        let mut sent = 0;
        a.sent();
        for _ in 0..200 {
            // (what it loses is over)
            a.sent = a.sent.map(|s| s - Aim::SETTLES);
            if a.look(off, fps) {
                off = lost - a.lead;
                a.sent();
                sent += 1
            }
        }
        assert!(off.abs() * fps < 0.34 && sent == 1, "{off} s beside, sent {sent} times");
        let still = |a: &mut Aim, off: f64| (0..20).any(|_| a.look(off, fps));
        assert!(!still(&mut a, 0.9 / fps), "half a frame and a little more");
        assert!(still(&mut a, 1.4 / fps), "more than a frame");
        assert!(a.sent.is_some() && Aim::default().look(5.0, fps), "another place altogether: at once");
    }
    /// Code of a loopback, fed as it would come in, block by block in real time: the playhead holds within a frame in two seconds, runs on through ten
    /// frames without code, and stops when the code has been gone for longer than the freewheel. The offset is added.
    #[test]
    fn the_playhead_follows_the_code() {
        let rate = FrameRate::new(25, 1);
        let mut p = Project { next_id: 1000, ..Default::default() };
        // a minute of something to play
        let c = std::sync::Arc::new(Clip {
            id: 30,
            kind: ClipKind::Generator,
            generator: "solid".into(),
            dur: Time::SECOND * 60,
            ..Default::default()
        });
        let v = std::sync::Arc::new(Track { id: 10, kind: TrackKind::Video, clips: vec![c], ..Default::default() });
        p.active_sequence =
            p.add_sequence(Sequence { name: "T".into(), rate, start_tc: Time::SECOND * 3600, video: vec![v], ..Default::default() });
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let s = Settings { channel: 2, offset: 5, freewheel: 15.0 };
        let mut ear = e.chase.start_fed(e.playback.clone(), &s, 2, 48_000.0).unwrap();
        // 01:00:10:00 on, on the second channel; ten frames gone after 3 s, then the code stops at 5 s
        let first = rate.parse_timecode("01:00:10:00").unwrap().0;
        let mut w = Writer::new(rate, false, 48_000, first);
        let (block, t0, start) = (480usize, std::time::Instant::now(), host_time_ns());
        let (mut mono, mut x, mut n) = (vec![0f32; block], vec![0f32; 2 * block], 0usize);
        let (mut at2, mut gone, mut after) = (None, vec![], None);
        while t0.elapsed() < Duration::from_secs(8) {
            let due = start + (n as f64 * 1e9 / 48_000.0) as u64;
            if host_time_ns() < due {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            w.fill(&mut mono);
            let secs = n as f64 / 48_000.0;
            let silent = (3.0..3.4).contains(&secs) || secs >= 5.0;
            for (k, v) in mono.iter().enumerate() {
                x[2 * k + 1] = if silent { 0.0 } else { *v };
            }
            ear.push(&x, due);
            n += block;
            // where the code is, as the clock of the test says it, against where the playhead is
            let code = first as f64 + secs * 25.0 + 5.0;
            let truth = Time::from_secs(code / 25.0) - Time::SECOND * 3600;
            let off = (e.playback.position() - truth).secs() * 25.0;
            if (2.0..2.02).contains(&secs) {
                at2 = Some((e.playback.is_playing(), off, e.chase.seen().unwrap()));
            }
            if (3.1..3.5).contains(&secs) {
                gone.push((e.playback.is_playing(), off, e.chase.seen().unwrap().state));
            }
            if secs > 6.5 && after.is_none() {
                after = Some((e.playback.is_playing(), e.chase.seen().unwrap().state));
            }
        }
        let (playing, off, seen) = at2.unwrap();
        assert!(playing && off.abs() < 1.0 && seen.state == State::Locked, "at 2 s: {off} frames, {seen:?}");
        assert!(gone.iter().all(|g| g.0 && g.1.abs() < 1.0 && g.2 != State::Off), "{gone:?}");
        assert!(gone.iter().any(|g| g.2 == State::Freewheel), "{gone:?}");
        assert_eq!(after, Some((false, State::Off)));
        e.chase.stop();
    }
}
