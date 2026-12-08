//! The picture and the sound of the viewer for people elsewhere: the page for browsers (play-remote-monitor) and SRT for programs (play-ndi). Each is on until the person
//! ends it or switches it off, the Mac sleeps or Pounce ends; nothing of it is kept, and none begins by itself.
//!
//! Playback does not wait for it: a thread of its own looks at what is shown and at what was heard. A timeline that no window shows is drawn for it
//! (`Playback::seen_elsewhere`). It draws on the background queue, has the cores that nobody else
//! wants, and what it cannot do in time it leaves out of the stream. While nobody looks nothing is drawn at all. The page is coded on the processor; SRT has the
//! hardware encoder, and gives it back while a render works with it (not while that stands still for whoever plays).
use crate::export::Exporter;
use crate::playback::{Playback, ViewerFrame};
use crate::sound::Sound;
use parking_lot::Mutex;
use pn_audio::device::host_time_ns;
use pn_base::{Context, FrameRate, Result, ensure, logw, sys};
use pn_gpu::{Target, Tex, fmt, fourcc, gpu};
use pn_live::hub::{Hub, Kind as Part, Unit};
use pn_live::ts::Mux;
use pn_live::{udp::Srt, watch::Watch};
use pn_media::PixelBuffer;
use pn_media::live::{Aac, Avc, Vp9};
use pn_model::{ProjectRef, Sequence};
use pn_render::Levels;
use pn_render::viewer::{Screen, Viewer, ViewerParams};
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A page for browsers.
    Monitor,
    /// For programs.
    Srt,
}
pub const KINDS: [Kind; 2] = [Kind::Monitor, Kind::Srt];
/// The side of the viewer that a stream shows: the page the viewer as the person sees it (the side that plays), SRT the programme (the timeline), whatever
/// the source side plays.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Timeline,
    Source,
}
pub const HEIGHTS: [u32; 2] = [1080, 720];
#[derive(Clone, Debug)]
pub struct Plan {
    /// Lines of the picture at most.
    pub height: u32,
    /// Devices of the local network may look; else this Mac alone.
    pub network: bool,
    pub port: u16,
    /// What programs show of SRT.
    pub name: String,
}
impl Default for Plan {
    fn default() -> Plan {
        Plan { height: 1080, network: true, port: 0, name: "Pounce".into() }
    }
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct Status {
    pub kind: Kind,
    pub urls: Vec<String>,
    /// What is typed at the page. (That of SRT is in its address.)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Too many wrong codes were typed: a new one is needed.
    pub shut: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fingerprint: String,
    pub watching: Vec<String>,
    pub seconds: u64,
    /// Pictures that went out, and those of the viewer that did not.
    pub pictures: u64,
    pub left_out: u64,
    /// It stands still while a render has the encoder.
    pub waits: bool,
    /// Sessions of the hardware encoder that were begun.
    pub sessions: u64,
    /// Of which side of the viewer the last picture was, and which one of it (`ViewerFrame::serial`).
    pub shows: Side,
    #[serde(skip)]
    pub picture: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}
enum To {
    Watch(Watch),
    Srt(Arc<Srt>),
}
#[derive(Default)]
struct Told {
    over: AtomicBool,
    pictures: AtomicU64,
    left_out: AtomicU64,
    waits: AtomicBool,
    /// Of the hardware encoder.
    sessions: AtomicU64,
    /// The last picture was of the source side.
    source: AtomicBool,
    /// Its number.
    picture: AtomicU64,
    error: Mutex<String>,
}
struct Running {
    kind: Kind,
    to: To,
    told: Arc<Told>,
    since: Instant,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.told.over.store(true, Release);
        if let To::Watch(w) = &self.to {
            w.page.hub.end()
        }
        // (it gives the encoder back before this returns)
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
/// What a stream looks at.
#[derive(Clone)]
struct Seen {
    play: [Arc<Playback>; 2],
    sound: Arc<Sound>,
    exporter: Arc<Exporter>,
}
pub(crate) type Call = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;
pub(crate) fn call(c: &Call) {
    let f = c.lock().clone();
    if let Some(f) = f {
        f()
    }
}
pub struct Live {
    of: Seen,
    all: Mutex<Vec<Running>>,
    on_change: Call,
}
impl Live {
    pub fn new(play: [Arc<Playback>; 2], sound: Arc<Sound>, exporter: Arc<Exporter>) -> Live {
        Live { of: Seen { play, sound, exporter }, all: Mutex::default(), on_change: Call::default() }
    }
    /// Called when a stream begins or ends, and when somebody comes or goes.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.on_change.lock() = Some(Arc::new(f))
    }
    fn changed(&self) {
        call(&self.on_change)
    }
    pub fn on(&self) -> bool {
        !self.all.lock().is_empty()
    }
    pub fn is_on(&self, k: Kind) -> bool {
        self.all.lock().iter().any(|r| r.kind == k)
    }
    /// Somebody looks at this moment.
    pub fn watched(&self) -> usize {
        self.all.lock().iter().map(|r| r.count()).sum()
    }
    pub fn start(&self, kind: Kind, plan: Plan) -> Result<()> {
        ensure!(HEIGHTS.contains(&plan.height), "height: {}", HEIGHTS.map(|h| h.to_string()).join(" or "));
        let mut all = self.all.lock();
        ensure!(!all.iter().any(|r| r.kind == kind), "it is on already");
        // what Cargo starts (tests) is heard by this Mac alone, and no firewall asks about it
        let mut places: Vec<IpAddr> = if plan.network && pn_base::person::devices() { sys::net::near().into_iter().map(IpAddr::V4).collect() } else { vec![] };
        if kind == Kind::Srt || places.is_empty() {
            ensure!(!plan.network || !places.is_empty() || !pn_base::person::devices(), "this Mac is in no network in which somebody could look");
            places.push(Ipv4Addr::LOCALHOST.into())
        }
        let told: Arc<Told> = Arc::default();
        let (of, t2, height) = (self.of.clone(), told.clone(), plan.height);
        let tell = self.on_change.clone();
        let (to, thread) = match kind {
            Kind::Monitor => {
                let hub = Arc::new(Hub::default());
                let w = Watch::start(&places, plan.port, hub.clone())?;
                (To::Watch(w), sys::spawn("pounce.live", sys::Qos::Utility, move || guarded(&t2, || monitor(&of, &hub, &t2, height, &tell))))
            }
            Kind::Srt => {
                let s = Arc::new(Srt::start(&places, plan.port, 120)?);
                let s2 = s.clone();
                (To::Srt(s), sys::spawn("pounce.live", sys::Qos::UserInitiated, move || guarded(&t2, || programme(&of, &s2, &t2, plan.height, &plan.name, &tell))))
            }
        };
        all.push(Running { kind, to, told, since: Instant::now(), thread: Some(thread) });
        drop(all);
        self.changed();
        Ok(())
    }
    /// Ends it: nobody sees anything any more when this returns. False: it was off.
    pub fn stop(&self, kind: Option<Kind>) -> bool {
        let gone: Vec<Running> = self.all.lock().extract_if(.., |r| kind.is_none_or(|k| r.kind == k)).collect();
        let any = !gone.is_empty();
        drop(gone);
        if any {
            self.changed()
        }
        any
    }
    /// Another code of the page, or passphrase of SRT: whoever came with the one before sees nothing more, and comes again with this one alone.
    pub fn new_code(&self, kind: Kind) -> Result<()> {
        let all = self.all.lock();
        match &all.iter().find(|r| r.kind == kind).with_context(|| if kind == Kind::Monitor { "nothing is shown to browsers" } else { "nothing is sent as SRT" })?.to {
            To::Watch(w) => w.page.gate.renew(),
            To::Srt(s) => s.renew(),
        }
        drop(all);
        self.changed();
        Ok(())
    }
    /// What goes on, in a few words ("page · 2 watching").
    pub fn words(&self) -> String {
        self.all.lock().iter().map(|r| format!("{} · {}", if r.kind == Kind::Monitor { "page" } else { "SRT" }, r.count())).collect::<Vec<_>>().join(", ")
    }
    pub fn status(&self) -> Vec<Status> {
        self.all.lock().iter().map(Running::status).collect()
    }
}
impl Running {
    fn count(&self) -> usize {
        match &self.to {
            To::Watch(w) => w.page.hub.count(),
            To::Srt(s) => s.count(),
        }
    }
    fn status(&self) -> Status {
        let (urls, code, shut, fingerprint, watching) = match &self.to {
            To::Watch(w) => (w.urls.clone(), w.page.gate.code(), w.page.gate.shut(), w.fingerprint.clone(), w.page.hub.lookers().into_iter().map(|l| l.name).collect()),
            To::Srt(s) => (s.urls(), String::new(), false, String::new(), s.callers().into_iter().map(|c| c.from.ip().to_string()).collect()),
        };
        Status { kind: self.kind, urls, code, shut, fingerprint, watching, seconds: self.since.elapsed().as_secs(), pictures: self.told.pictures.load(Relaxed), left_out: self.told.left_out.load(Relaxed), waits: self.told.waits.load(Relaxed), sessions: self.told.sessions.load(Relaxed), shows: if self.told.source.load(Relaxed) { Side::Source } else { Side::Timeline }, picture: self.told.picture.load(Relaxed), error: self.told.error.lock().clone() }
    }
}
fn guarded(t: &Told, f: impl FnOnce() -> Result<()>) {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(pn_base::anyhow!("internal error (see log)")));
    if let Err(e) = r {
        logw!("live", "{e:#}");
        *t.error.lock() = format!("{e:#}")
    }
}
// ------------------------------------------------------------------ what is seen
/// No window has asked for so long: it is hidden, or shows something else.
pub(crate) const HIDDEN: Duration = Duration::from_millis(100);
/// The frame that a stream shows (`Side`): of the page what the person sees, the side that plays, else the timeline; of SRT the timeline. The windows draw it as they
/// show it; a timeline that none of them shows is drawn for the stream, and what plays while none asks for pictures plays at the pace of the stream.
fn shown(of: &Seen, kind: Kind, told: &Told, height: u32) -> Option<(Arc<ViewerFrame>, ProjectRef)> {
    let p = match kind {
        Kind::Monitor => of.play.iter().find(|p| p.is_playing()).unwrap_or(&of.play[0]),
        Kind::Srt => &of.play[0],
    };
    let timeline = Arc::ptr_eq(p, &of.play[0]);
    told.source.store(!timeline, Relaxed);
    if timeline {
        p.seen_elsewhere(|s| drawn(s, height))
    }
    let f = if p.is_playing() && p.unasked(HIDDEN) { p.due() } else { p.on_screen() }?;
    told.picture.store(f.serial, Relaxed);
    Some((f, p.project()))
}
/// What a headset shows of the picture (`pn_live`, xr.js): everything around ("sphere"), the half in front ("half"), or a screen (""); and where the eyes lie in it ("beside",
/// "above", "" where there is one). As the viewer shows it: a look in one direction is flat.
fn around(of: &Seen, told: &Told, (f, p): &(Arc<ViewerFrame>, ProjectRef)) -> [&'static str; 2] {
    let v = of.play[told.source.load(Relaxed) as usize].view();
    let s = p.seq(f.seq);
    let round = s.filter(|s| s.sphere && v.look.is_none() && v.job.is_none() && v.only.is_none());
    [round.map_or("", |s| if s.vr180 { "half" } else { "sphere" }), match v.eye { 3 => "beside", 4 => "above", _ => "" }]
}
/// Makes of a frame what an encoder takes: scaled into `size` with its bars, as a display of sRGB shows it.
#[derive(Default)]
struct Camera {
    v: Viewer,
    on: Option<Tex>,
}
impl Camera {
    fn take(&mut self, (f, p): &(Arc<ViewerFrame>, ProjectRef), (w, h): (u32, u32), n: u32) -> Result<PixelBuffer> {
        let q = &gpu().background;
        if self.on.as_ref().is_none_or(|t| (t.width(), t.height()) != (w, h)) {
            self.on = Some(q.texture(w, h, fmt::RGBA16F))
        }
        let on = self.on.clone().context("no texture")?;
        let c = p.seq(f.seq).map(|s| p.color_of(s).clone()).unwrap_or_default();
        let rendering = pn_render::Rendering { drt: pn_color::Drt::parse(&c.drt), peak: f.peak, white: c.paper_white, contrast: c.contrast, ..Default::default() };
        let src = pn_render::scopes::Source { tex: f.tex.clone(), space: pn_color::space(&f.out_space), rendering };
        let all = [0.0, 0.0, w as f32, h as f32];
        let rect = ViewerParams::fit(((shape(f, p) * 10_000.0) as u32, 10_000), all, 1.0, [0.0; 2]);
        let params = ViewerParams { screen: Screen { wide: false, headroom: 1.0 }, ..ViewerParams::new(rect, all) };
        let out = PixelBuffer::new(w, h, fourcc(b"420v"))?;
        let mut cmd = q.cmd("live");
        cmd.render("live.clear", &[Target::clear(&on, [0.0, 0.0, 0.0, 1.0])], |_| ());
        self.v.draw(&mut cmd, q, &src, None, &params, &on)?;
        pn_render::to_pixel_buffer(&mut cmd, &on, &out, 1, Levels::Video, n)?;
        ensure!(cmd.commit().wait()?.ok, "the GPU could not draw the picture");
        Ok(out.freeze())
    }
}
/// Width by height, as it is seen.
pub(crate) fn shape(f: &ViewerFrame, p: &ProjectRef) -> f64 {
    p.seq(f.seq).map_or(f.tex.width() as f64 / f.tex.height().max(1) as f64, |s| shape_of(s)).clamp(0.25, 4.0)
}
fn shape_of(s: &Sequence) -> f64 {
    let (a, b) = s.pixel_aspect();
    s.width as f64 * a as f64 / (s.height.max(1) as f64 * b.max(1) as f64)
}
/// How large a timeline is drawn for a stream: as it is sent, and no larger than it is.
fn drawn(s: &Sequence, height: u32) -> (u32, u32) {
    let (w, h) = sized(shape_of(s).clamp(0.25, 4.0), height);
    if w > s.width || h > s.height { (s.width.max(16), s.height.max(16)) } else { (w, h) }
}
/// The same within a frame of so many pixels.
pub(crate) fn within(s: &Sequence, (w, h): (u32, u32)) -> (u32, u32) {
    let a = shape_of(s).clamp(0.25, 4.0);
    let (x, y) = if a * h as f64 > w as f64 { (w, (w as f64 / a).round() as u32) } else { ((h as f64 * a).round() as u32, h) };
    if x > s.width || y > s.height { (s.width.max(16), s.height.max(16)) } else { (x.max(16), y.max(16)) }
}
/// Even, no more lines than asked for, in the shape of the timeline.
fn size((f, p): &(Arc<ViewerFrame>, ProjectRef), height: u32) -> (u32, u32) {
    sized(shape(f, p), height)
}
fn sized(a: f64, height: u32) -> (u32, u32) {
    // (as many pixels as a picture of 16:9 of that height)
    let area = (height * height * 16 / 9) as f64;
    let h = (area / a).sqrt().min(height as f64 * 16.0 / 9.0);
    let even = |x: f64| ((x / 2.0).round() as u32 * 2).max(2);
    (even(h * a), even(h))
}
fn rate(of: &Seen) -> FrameRate {
    let r = of.play[0].sequence().map_or(FrameRate::new(30, 1), |s| s.rate);
    let mut k = 1;
    while r.fps() / k as f64 > 61.0 {
        k *= 2
    }
    FrameRate::new(r.num, r.den * k)
}
// ------------------------------------------------------------------ what is heard
/// The sound of the output with the times of the stream. `fills`: silence where nothing is played, so that it never ends.
struct Ear {
    from: u64,
    /// Microseconds of the stream of the next sample.
    next: Option<f64>,
    fills: bool,
    buf: Vec<[f32; 2]>,
}
const RATE: f64 = 48_000.0;
impl Ear {
    fn new(fills: bool) -> Ear {
        Ear { from: u64::MAX, next: None, fills, buf: vec![] }
    }
    /// What was heard since the last call, and from when on. `began`: host time of the beginning of the stream, ns. `of`: of this side alone; what is heard of
    /// another is nothing.
    fn hear(&mut self, s: &Sound, began: u64, of: Option<&Arc<Playback>>) -> Vec<(f64, Vec<f32>)> {
        let mut out = vec![];
        let now = host_time_ns().saturating_sub(began) as f64 / 1e3;
        let mut host = 0;
        if let Some(p) = s.opened() {
            (self.from, host) = p.taken(self.from, &mut self.buf);
            if of.is_some_and(|of| s.another(of)) {
                self.buf.clear()
            }
        }
        if !self.buf.is_empty() {
            let at = (host as f64 - began as f64) / 1e3;
            // (times of the device tremble a little; a place that was put elsewhere is a gap, or a jump)
            let next = self.next.filter(|n| (at - n).abs() < 30_000.0);
            let mut at = next.unwrap_or(at);
            let mut x: Vec<f32> = self.buf.iter().flatten().copied().collect();
            if let (None, true, Some(n)) = (next, self.fills, self.next) {
                if at > n {
                    out.push((n, silence(at - n)))
                } else {
                    // what is said already is not said again
                    let cut = ((n - at) / 1e6 * RATE).round() as usize;
                    x.drain(..(2 * cut).min(x.len()));
                    at = n
                }
            }
            let long = (x.len() / 2) as f64 / RATE * 1e6;
            // (slowly back to what the device says)
            self.next = Some(at + long + ((host as f64 - began as f64) / 1e3 - at).clamp(-20.0, 20.0));
            if !x.is_empty() {
                out.push((at, x))
            }
            self.buf.clear()
        } else if self.fills {
            let n = *self.next.get_or_insert(now);
            // (what is played is ahead of now by what the device has in hand)
            if now - n > 60_000.0 {
                out.push((n, silence(now - n - 20_000.0)));
                self.next = Some(now - 20_000.0)
            }
        }
        out
    }
}
fn silence(us: f64) -> Vec<f32> {
    vec![0.0; 2 * (us.min(1e6) / 1e6 * RATE).round() as usize]
}
// ------------------------------------------------------------------ the page
/// How often it looks whether there is something new.
const LOOK: Duration = Duration::from_millis(4);
fn monitor(of: &Seen, hub: &Hub, told: &Told, height: u32, tell: &Call) -> Result<()> {
    let mut were = 0;
    let began = host_time_ns();
    let us = || (host_time_ns() - began) / 1000;
    let mut cam = Camera::default();
    let mut coder: Option<(Vp9, ((u32, u32), [&str; 2]))> = None;
    let mut ear = Ear::new(false);
    // serial of the picture that went out, how often, when; number of the next one
    let (mut sent, mut times, mut when) = (u64::MAX, 0u32, 0u64);
    while !told.over.load(Acquire) {
        if hub.count() != were {
            were = hub.count();
            call(tell)
        }
        if hub.count() == 0 {
            // nobody looks: nothing is drawn, nothing is coded
            (coder, ear.from) = (None, u64::MAX);
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        for (at, x) in ear.hear(&of.sound, began, None) {
            let data = x.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
            hub.put(Unit { kind: Part::Sound, key: true, at: at.max(0.0) as u64, data })
        }
        let key = hub.wants_key();
        let now = us();
        let f = shown(of, Kind::Monitor, told, height);
        // a still is sharpened three times, then it is said once a second that it is there; a render that runs has the cores
        let pause = if of.exporter.works() { 80_000 } else { 14_000 };
        told.waits.store(false, Relaxed);
        let new = f.as_ref().is_some_and(|f| f.0.serial != sent);
        let due = now >= when + pause && (new || times < 4) || now >= when + 1_000_000;
        let Some(f) = f.filter(|_| due || key) else {
            if key {
                // (asked for once, and there is nothing to show yet)
                std::thread::sleep(LOOK)
            }
            std::thread::sleep(LOOK);
            continue;
        };
        let wh = size(&f, height);
        let how = around(of, told, &f);
        if coder.as_ref().is_none_or(|c| c.1 != (wh, how)) {
            let fps = rate(of).fps();
            let bits = if height > 720 { 8_000_000 } else { 4_500_000 };
            coder = Some((Vp9::new(wh.0, wh.1, bits)?, (wh, how)));
            // profile 0, level 4.1, 8 bits (VP Codec ISO Media File Format Binding, "codecs")
            let codec = if fps > 31.0 { "vp09.00.41.08" } else { "vp09.00.40.08" };
            hub.put(Unit { kind: Part::Head, key: true, at: now, data: format!(r#"{{"codec":"{codec}","width":{},"height":{},"around":"{}","eyes":"{}"}}"#, wh.0, wh.1, how[0], how[1]).into_bytes() })
        }
        let pb = match cam.take(&f, wh, sent as u32) {
            Ok(p) => p,
            Err(e) => {
                logw!("live", "{e:#}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let c = &mut coder.as_mut().context("no encoder")?.0;
        // (it is told when it was seen first, as the sound is told when it was heard)
        let at = f.0.shown.load(Relaxed).max(began).saturating_sub(began) / 1000;
        if let Some((key, data)) = c.encode(now as i64 / 1000, &pb, key)? {
            hub.put(Unit { kind: Part::Picture, key, at: at.min(now), data });
            told.pictures.fetch_add(1, Relaxed);
        }
        if new {
            // (numbers of pictures that were drawn and not shown are not those that are missing: what was shown is counted by who shows it)
            told.left_out.store(hub.lookers().iter().map(|l| l.lost).sum(), Relaxed);
            times = 0
        }
        times += 1;
        (sent, when) = (f.0.serial, now)
    }
    Ok(())
}
// ------------------------------------------------------------------ SRT
fn programme(of: &Seen, to: &Arc<Srt>, told: &Arc<Told>, height: u32, name: &str, tell: &Call) -> Result<()> {
    let mut were = 0;
    let began = host_time_ns();
    let us = || (host_time_ns() - began) as f64 / 1e3;
    let mut mux = Mux::default();
    mux.name = name.into();
    let mux = Arc::new(Mutex::new(mux));
    let mut cam = Camera::default();
    let mut coder: Option<Coder> = None;
    let mut ear = Ear::new(true);
    let mut aac = Aac::new(192_000)?;
    // packets of sound are told from the first sample that went into them
    let mut heard: Option<(f64, f64)> = None;
    let mut n = 0i64;
    // (an encoder that could not be had is asked for again after a while; meanwhile the clock and the sound go on)
    let mut again = 0.0;
    while !told.over.load(Acquire) {
        if to.count() != were {
            were = to.count();
            call(tell)
        }
        if to.count() == 0 {
            (coder, heard, ear) = (None, None, Ear::new(true));
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        let rate = rate(of);
        let frame = 1e6 / rate.fps();
        let now = us();
        // (a picture is due at its time; those that were missed are left out)
        let next = (now / frame).floor() as i64;
        if next > n {
            told.left_out.fetch_add((next - n - 1).max(0) as u64 * coder.is_some() as u64, Relaxed);
            n = next;
            let mut o = vec![];
            for (at, x) in ear.hear(&of.sound, began, Some(&of.play[0])) {
                let h = heard.get_or_insert((at, 0.0));
                if (h.0 + h.1 - at).abs() > 100_000.0 {
                    *h = (at, 0.0)
                }
                h.1 += (x.len() / 2) as f64 / RATE * 1e6;
                for p in aac.push(&x)? {
                    // (the encoder begins 2112 samples before the first one: TN2258)
                    let t = (h.0 - 2112.0 / RATE * 1e6).max(0.0);
                    mux.lock().sound(to_90k(t), &p, &mut o);
                    let long = 1024.0 / RATE * 1e6;
                    *h = (h.0 + long, h.1 - long)
                }
            }
            // a render of the person has the encoder, and the stream none
            let waits = of.exporter.encodes();
            told.waits.store(waits, Relaxed);
            if waits {
                drop(coder.take())
            }
            match shown(of, Kind::Srt, told, height).filter(|_| !waits) {
                Some(f) if now >= again => {
                    let wh = size(&f, height);
                    if coder.as_ref().is_none_or(|c| c.is != (wh, rate) || c.broke.load(Acquire)) {
                        // (the one before has left the encoder first)
                        drop(coder.take());
                        match Coder::new(wh, rate, height, &mux, to, told) {
                            Ok(c) => {
                                told.sessions.fetch_add(1, Relaxed);
                                told.error.lock().clear();
                                coder = Some(c)
                            }
                            Err(e) => {
                                logw!("live", "{e:#}");
                                *told.error.lock() = format!("{e:#}");
                                again = now + 2e6
                            }
                        }
                    }
                    match coder.as_mut() {
                        // (one that is behind is not given more)
                        Some(c) if c.times.lock().len() < 4 => {
                            if let Err(e) = c.take(&mut cam, &f, n, to_90k(n as f64 * frame)) {
                                logw!("live", "{e:#}");
                                c.broke.store(true, Release)
                            }
                        }
                        Some(_) => {
                            told.left_out.fetch_add(1, Relaxed);
                        }
                        None => mux.lock().clock(to_90k(now), &mut o),
                    }
                }
                _ => mux.lock().clock(to_90k(now), &mut o),
            }
            to.send(&o)
        } else {
            std::thread::sleep(Duration::from_micros(((n + 1) as f64 * frame - now).clamp(500.0, 10_000.0) as u64))
        }
    }
    Ok(())
}
fn to_90k(us: f64) -> u64 {
    (us * 0.09).round() as u64
}
struct Coder {
    e: Avc,
    is: ((u32, u32), FrameRate),
    /// Numbers of what is inside, and their times.
    times: Arc<Mutex<VecDeque<(i64, u64)>>>,
    broke: Arc<AtomicBool>,
    first: i64,
}
impl Coder {
    fn new(wh: (u32, u32), rate: FrameRate, height: u32, mux: &Arc<Mutex<Mux>>, to: &Arc<Srt>, told: &Arc<Told>) -> Result<Coder> {
        let times: Arc<Mutex<VecDeque<(i64, u64)>>> = Arc::default();
        let broke: Arc<AtomicBool> = Arc::default();
        let (m, s, t, b, told) = (mux.clone(), to.clone(), times.clone(), broke.clone(), told.clone());
        let on = move |r: Result<(i64, bool, Vec<u8>)>| match r {
            Ok((n, key, d)) => {
                let Some((_, at)) = ({ let mut t = t.lock(); t.iter().position(|x| x.0 == n).and_then(|i| t.remove(i)) }) else { return };
                let mut o = vec![];
                m.lock().picture(at, key, &d, &mut o);
                s.send(&o);
                told.pictures.fetch_add(1, Relaxed);
            }
            Err(e) => {
                logw!("live", "{e:#}");
                b.store(true, Release)
            }
        };
        let bits = if height > 720 { 10_000_000 } else { 6_000_000 };
        Ok(Coder { e: Avc::new(wh.0, wh.1, rate, bits, Arc::new(on))?, is: (wh, rate), times, broke, first: -1 })
    }
    /// `at`: when it is due (90 kHz).
    fn take(&mut self, cam: &mut Camera, f: &(Arc<ViewerFrame>, ProjectRef), n: i64, at: u64) -> Result<()> {
        let pb = cam.take(f, self.is.0, n as u32)?;
        if self.first < 0 {
            self.first = n
        }
        self.times.lock().push_back((n - self.first, at));
        self.e.encode(n - self.first, &pb)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::Time;
    use pn_model::{Clip, ClipKind, Document, Project, Track, TrackKind};
    /// SRT is the programme: what is heard of the source side does not go out with it, and no hole is left there. The page has what the person hears.
    #[test]
    fn the_sound_of_the_source_side_is_not_the_programmes() {
        let mut p = Project::default();
        let mut tone = || {
            let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "tone".into(), dur: Time::from_secs(60.0), ..Default::default() };
            let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
            p.add_sequence(Sequence { width: 64, height: 36, audio: vec![Arc::new(t)], ..Default::default() })
        };
        let (cut, other) = (tone(), tone());
        p.active_sequence = cut;
        let e = crate::Engine::with(Document::new(p));
        e.sound.set_silent();
        e.playback.set_sequence(cut);
        e.source.set_sequence(other);
        // (the programme again after the source side: it is heard again)
        for (pb, programme) in [(&e.playback, true), (&e.source, false), (&e.playback, true)] {
            pb.play(1.0);
            let mut ears = [(Ear::new(true), Some(&e.playback)), (Ear::new(false), None)];
            let began = host_time_ns();
            let (mut loud, mut long) = ([0f32; 2], [0usize; 2]);
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(20));
                for (k, (ear, of)) in ears.iter_mut().enumerate() {
                    for (_, x) in ear.hear(&e.sound, began, *of) {
                        loud[k] = x.iter().fold(loud[k], |m, v| m.max(v.abs()));
                        long[k] += x.len() / 2
                    }
                }
            }
            pb.pause();
            assert!(loud[1] > 0.01, "the page hears nothing: {loud:?}");
            assert_eq!(loud[0] > 0.01, programme, "SRT: {loud:?}");
            assert!(long[0] as f64 > 0.7 * RATE, "SRT has {} samples of a second", long[0]);
        }
    }
    /// What the page tells a headset of the picture: what the timeline is, and how the viewer shows it.
    #[test]
    fn a_headset_is_told_what_it_shows() {
        let mut p = Project::default();
        let mut made = |sphere, vr180| p.add_sequence(Sequence { width: 64, height: 32, sphere, vr180, stereo: true, ..Default::default() });
        let (flat, round, half) = (made(false, false), made(true, false), made(true, true));
        let e = crate::Engine::with(Document::new(p));
        let (of, told) = (Seen { play: [e.playback.clone(), e.source.clone()], sound: e.sound.clone(), exporter: e.exporter.clone() }, Told::default());
        let how = |seq| {
            let mut f = ViewerFrame::of(gpu().main.texture(2, 2, fmt::RGBA16F), 0);
            f.seq = seq;
            around(&of, &told, &(Arc::new(f), e.doc.snapshot()))
        };
        assert_eq!([how(flat), how(round), how(half)], [["", ""], ["sphere", ""], ["half", ""]]);
        for (eye, at) in [(1, ""), (2, ""), (3, "beside"), (4, "above"), (5, ""), (6, "")] {
            e.playback.set_look(None, eye);
            assert_eq!([how(flat), how(round)], [["", at], ["sphere", at]], "{eye}");
        }
        // a look in one direction is flat
        e.playback.set_look(Some([30.0, 0.0, 90.0]), 3);
        assert_eq!([how(round), how(half)], [["", "beside"]; 2]);
        // and of the source side, when that is what is shown
        told.source.store(true, Relaxed);
        assert_eq!(how(round), ["sphere", ""]);
    }
}
