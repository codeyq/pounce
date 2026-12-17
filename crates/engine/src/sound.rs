//! Sound of the engine: one player shared by the timeline and the source viewer (the audio clock is the master clock of playback), and
//! the mixdown of exports.
use crate::export::{MixFactory, MixSource};
use crate::playback::{MasterClock, Playback};
use crate::rank::{self, Held, Ranked};
use pn_audio::{DeviceChoice, MediaAssets, MeterFrame, OfflineMix, Player, PlayerConfig};
use arc_swap::ArcSwapOption;
use pn_base::*;
use pn_model::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

/// What was chosen for the output.
#[derive(Default)]
struct Output {
    /// Device; empty = the system's default.
    uid: String,
    /// Monitoring offsets by device, milliseconds.
    offsets: BTreeMap<String, f64>,
    /// Frames per callback, and pairs of channels by device.
    buffer: u32,
    pairs: BTreeMap<String, [u32; 2]>,
}
impl Output {
    /// Device and channels with a set of loudspeakers.
    fn with(&self, s: Option<&crate::speakers::Speakers>) -> (String, BTreeMap<String, [u32; 2]>) {
        let uid = s.filter(|s| !s.device.is_empty()).map_or(&self.uid, |s| &s.device).clone();
        let mut pairs = self.pairs.clone();
        if let Some(c) = s.and_then(|s| s.channels) {
            // (of the default one the identifier is not known here: it is the one that the system has now)
            let of = if uid.is_empty() { Player::devices().into_iter().find(|d| d.is_default).map(|d| d.uid).unwrap_or_default() } else { uid.clone() };
            pairs.insert(of, c);
        }
        (uid, pairs)
    }
}
#[derive(Default)]
pub struct Sound {
    pub assets: Arc<MediaAssets>,
    player: OnceLock<Option<Arc<Player>>>,
    device: Ranked<{ rank::DEVICE }, Output>,
    /// Which playback the player belongs to at the moment.
    owner: AtomicU32,
    /// Held while the player is told to play or to stop and for whom, so that the last word is said by whom it belongs to: without it a side
    /// that was paused while it started tells the player to play after the other has stopped it.
    turn: Ranked<{ rank::TURN }, ()>,
    last: AtomicU32,
    /// Everything that plays with this sound: one at a time.
    sides: Ranked<{ rank::SIDES }, Vec<(u32, Weak<Playback>)>>,
    /// Playing without the device, which does not run.
    stalled: AtomicBool,
    /// No device is wanted (tests, servers).
    silent: AtomicBool,
    machine: OnceLock<Arc<crate::health::Health>>,
    /// Called when the player is about to be told to play.
    #[cfg(test)]
    about_to_play: parking_lot::Mutex<Option<Box<dyn Fn() + Send>>>,
}
impl Sound {
    /// From now on nothing opens a device; the clock runs silently.
    pub fn set_silent(&self) {
        self.silent.store(true, Release)
    }
    /// It was told to (`set_silent`), whatever the environment says.
    pub fn was_silenced(&self) -> bool {
        self.silent.load(Acquire)
    }
    /// No device is used, neither for output nor for input.
    pub fn is_silent(&self) -> bool {
        self.silent()
    }
    fn silent(&self) -> bool {
        self.silent.load(Acquire) || std::env::var("POUNCE_AUDIO").is_ok_and(|v| v == "null")
    }
    /// No device: wanted so, unless this process has virtual ones only.
    fn none(&self) -> bool {
        self.silent() && !pn_audio::device::ports::pretended()
    }
    /// The player; opens the output device on first use. `POUNCE_AUDIO=null` plays silently.
    pub fn player(&self) -> Option<&Arc<Player>> {
        self.player
            .get_or_init(|| {
                let room = crate::speakers::room();
                let o = self.device.lock();
                let (uid, pairs) = o.with(room.in_use());
                let device = if self.none() { DeviceChoice::Null } else { choice(&uid) };
                let cfg = PlayerConfig { device, offsets: o.offsets.clone(), buffer: o.buffer, pairs, ..Default::default() };
                drop(o);
                match Player::new(cfg, self.assets.clone()) {
                    Ok(p) => {
                        let (trim, delay) = room.in_use().map_or(Default::default(), |s| (s.trim, s.delay));
                        p.listen().set_speakers(trim, delay);
                        p.listen().set_reference(room.reference);
                        Some(p)
                    }
                    Err(e) => {
                        loge!("sound", "no audio output: {e:#}");
                        None
                    }
                }
            })
            .as_ref()
    }
    /// Play on this device (its identifier); "" follows the system.
    pub fn set_device(&self, uid: &str) {
        self.device.lock().uid = uid.into();
        let uid = self.device.lock().with(crate::speakers::room().in_use()).0;
        if let Some(p) = self.opened().filter(|_| !self.none()) {
            p.set_device(choice(&uid));
        }
    }
    /// The device is opened anew: the Mac has slept, and what was open may be dead.
    pub(crate) fn reopen(&self) {
        if let Some(p) = self.opened().filter(|_| !self.none()) {
            p.set_device(p.device_choice())
        }
        self.set_stalled(false)
    }
    /// The set of loudspeakers that is in use now (`speakers::room`) takes effect: device, channels, trims, delays, and the reference level.
    pub fn speakers_changed(&self) {
        let Some(p) = self.opened() else { return };
        let room = crate::speakers::room();
        let (uid, pairs) = self.device.lock().with(room.in_use());
        let buffer = self.device.lock().buffer;
        p.set_outputs(buffer, pairs);
        if !self.none() && p.device_choice() != choice(&uid) {
            p.set_device(choice(&uid));
        }
        let (trim, delay) = room.in_use().map_or(Default::default(), |s| (s.trim, s.delay));
        p.listen().set_speakers(trim, delay);
        p.listen().set_reference(room.reference);
    }
    /// The chosen device, "" = the system's default.
    pub fn device(&self) -> String {
        self.device.lock().uid.clone()
    }
    /// Monitoring offsets by output device ("": without one), milliseconds: positive, the sound of the device comes so much later than it says and
    /// the picture waits; negative, the picture comes first. Playback only: exports, measurements and frames know nothing of it.
    pub fn set_offsets(&self, ms: BTreeMap<String, f64>) {
        self.device.lock().offsets = ms.clone();
        if let Some(p) = self.opened() {
            p.set_offsets(ms)
        }
    }
    /// Frames per callback of the output device (0: as many as it has by itself), and which of its channels left and right go to, by device.
    pub fn set_outputs(&self, buffer: u32, pairs: BTreeMap<String, [u32; 2]>) {
        let mut o = self.device.lock();
        (o.buffer, o.pairs) = (buffer, pairs);
        let pairs = o.with(crate::speakers::room().in_use()).1;
        drop(o);
        if let Some(p) = self.opened() {
            p.set_outputs(buffer, pairs)
        }
    }
    /// What keeps picture and sound together, for `perf_stats`: the device that sounds, its latency as it says it, the person's offset.
    pub fn sync(&self) -> serde_json::Value {
        let Some(p) = self.opened() else { return serde_json::Value::Null };
        let device = p.device_now().flatten();
        serde_json::json!({
            "device": device.as_ref().map(|d| &d.0),
            "device_uid": device.as_ref().map(|d| &d.1),
            "device_channels": p.pair(),
            "device_latency_ms": p.output_latency().map(|x| (x * 1e5).round() / 100.0),
            "monitoring_offset_ms": p.offset(),
        })
    }
    /// The player if something has opened it.
    pub fn opened(&self) -> Option<&Arc<Player>> {
        self.player.get().and_then(Option::as_ref)
    }
    /// Nothing is heard although something plays: the device does not run, or there is none.
    pub fn stalled(&self) -> bool {
        match self.player.get() {
            Some(Some(p)) => self.stalled.load(Relaxed) || !self.none() && p.output_latency().is_none(),
            Some(None) => true,
            None => false,
        }
    }
    pub(crate) fn set_health(&self, h: &Arc<crate::health::Health>) {
        let _ = self.machine.set(h.clone());
    }
    /// It plays without the device, or with it again.
    fn set_stalled(&self, on: bool) {
        if self.stalled.swap(on, Relaxed) == on {
            return;
        }
        let Some(h) = self.machine.get() else { return };
        if on {
            let d = self.opened().and_then(|p| p.device_now()).flatten().map_or_else(|| self.device(), |d| d.0);
            h.tell(crate::health::Fault::Sound, &d, "the output device does not run; the picture plays on without sound");
        } else {
            h.over(crate::health::Fault::Sound, None)
        }
    }
    pub fn meters(&self) -> MeterFrame {
        self.opened().map(|p| p.meters()).unwrap_or_default()
    }
    /// Makes the sound the master clock of a playback.
    pub fn attach(self: &Arc<Self>, p: &Arc<Playback>) {
        let who = self.last.fetch_add(1, AcqRel) + 1;
        self.sides.lock().push((who, Arc::downgrade(p)));
        p.set_clock(Arc::new(Clock { sound: self.clone(), who, st: Ranked::default(), shown: ArcSwapOption::empty() }))
    }
    /// What is heard, if anything, is of another side than this one.
    pub(crate) fn another(&self, p: &Arc<Playback>) -> bool {
        let who = self.owner.load(Acquire);
        who != 0 && self.sides.lock().iter().any(|x| x.0 == who && !std::ptr::eq(x.1.as_ptr(), &**p))
    }
    /// `who` is about to be heard: whatever else plays is paused, not left running without its sound.
    fn quieten(&self, who: u32) {
        let others: Vec<Arc<Playback>> = self.sides.lock().iter().filter(|x| x.0 != who).filter_map(|x| x.1.upgrade()).collect();
        for p in others {
            p.pause()
        }
    }
    /// `who` is heard from now on, as long as the turn is held nobody else tells the player anything.
    fn take(&self, who: u32) -> Held<'_, { rank::TURN }, ()> {
        let turn = self.turn.lock();
        self.owner.store(who, Release);
        turn
    }
    /// The sound of playing on from `t` is opened and conformed first, whether a device is open or not.
    fn prepare(&self, p: &ProjectRef, seq: &SequenceRef, t: Time, speed: f64, may: &(dyn Fn(&Path) -> bool + Sync)) {
        let (a, b) = if speed < 0.0 { (2.0, 0.0) } else { (0.1, 2.0) };
        let range = (t - Time::from_secs(a), t + Time::from_secs(b));
        pn_audio::source::prepare(p, seq, range, PlayerConfig::default().rate, &*self.assets, may)
    }
    /// The plug-ins of a timeline open in the player, which plays it or rests. False: it plays something else.
    pub fn open_units(&self, p: &ProjectRef, seq: &SequenceRef) -> bool {
        let Some(pl) = self.player() else { return false };
        if !pl.is_playing() {
            let _turn = self.turn.lock();
            pl.set_project(p, seq);
            pl.prepare();
        }
        true
    }
    pub fn mix_factory(self: &Arc<Self>) -> MixFactory {
        let me = self.clone();
        Arc::new(move |p, s, rate| Ok(Box::new(Mix(OfflineMix::new(p, s, rate, me.assets.clone()))) as Box<dyn MixSource>))
    }
}
fn choice(uid: &str) -> DeviceChoice {
    if uid.is_empty() { DeviceChoice::Default } else { DeviceChoice::Uid(uid.into()) }
}
struct Mix(OfflineMix);
impl MixSource for Mix {
    fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        self.0.render(start, out)
    }
    fn render_bed(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        self.0.render_bed(start, out)
    }
    fn stop_with(&mut self, stop: Arc<AtomicBool>) {
        self.0.stop_with(stop)
    }
}
/// The device is dead when it has not asked for audio for this long; devices with a long way to the ear (Bluetooth) wake up slowly.
fn patience(latency: f64, known_dead: bool) -> Duration {
    if known_dead {
        return Duration::from_millis(300);
    }
    Duration::from_millis(700) + Duration::from_secs_f64((latency * 8.0).clamp(0.0, 2.3))
}
/// The device runs, but nothing of the new position is heard (files that take forever to open): the picture waits this long.
const HUNGRY: Duration = Duration::from_secs(4);
/// What the player says at one moment.
#[derive(Copy, Clone)]
struct Beat {
    /// Its position; stands at the start until the first sample is heard.
    dev: Time,
    /// How often the device asked for audio.
    callbacks: u64,
    now: Instant,
}
/// The device's clock, or the wall clock while the device does not run (a closed lid, a hung audio server, a sleeping interface): the
/// picture never stops because of the sound (E-10). When the device is back the sound starts again where the picture is, while the picture
/// goes on.
#[derive(Default)]
struct Watch {
    patience: Duration,
    /// Expected time from `play` to the first sample.
    lead: f64,
    began: Option<Instant>,
    /// Device position and when it last moved, callbacks and when they last grew.
    seen: Option<(Time, Instant)>,
    beat: Option<(u64, Instant)>,
    /// Running on the wall clock since.
    wall: Option<(Time, Instant)>,
    /// The sound was started again from here and is not heard yet.
    join: Option<Time>,
}
impl Watch {
    fn start(&mut self, t: Time, callbacks: u64, now: Instant, latency: Option<f64>, known_dead: bool) {
        let lead = if self.lead > 0.0 { self.lead } else { 0.1 + latency.unwrap_or(0.0) };
        let patience = patience(latency.unwrap_or(0.0), known_dead);
        *self = Watch { patience, lead, began: Some(now), seen: Some((t, now)), beat: Some((callbacks, now)), wall: None, join: None };
    }
    /// It went at this speed up to now.
    fn turn(&mut self, speed: f64, now: Instant) {
        if let Some((t, at)) = self.wall {
            self.wall = Some((t + Time::from_secs(now.saturating_duration_since(at).as_secs_f64() * speed), now))
        }
    }
    /// Position to show, and where the sound has to start again.
    fn position(&mut self, b: Beat, speed: f64, looped: Option<(Time, Time)>) -> (Time, Option<Time>) {
        let Beat { dev, callbacks, now } = b;
        let wrap = |p: Time, from: Time| wrapped(p, from, looped, speed);
        let since = |t: Instant| now.saturating_duration_since(t);
        let (last, moved_at) = self.seen.unwrap_or((dev, now));
        let moved = last != dev;
        if moved || self.seen.is_none() {
            self.seen = Some((dev, now));
        }
        if self.beat.is_none_or(|x| x.0 != callbacks) {
            self.beat = Some((callbacks, now));
        }
        if let Some((t, at)) = self.wall {
            let p = wrap(t + Time::from_secs(since(at).as_secs_f64() * speed), t);
            match self.join {
                None if moved => {
                    // it is back: the sound is ready when the picture gets there
                    let from = wrap(p + Time::from_secs(self.lead * speed), p);
                    self.join = Some(from);
                    return (p, Some(from));
                }
                Some(from) if (dev - from).0.abs() > FLICKS / 1000 && moved => {
                    (self.wall, self.join) = (None, None);
                    return (dev, None);
                }
                // it does not come after all
                Some(_) if since(self.seen.map_or(now, |x| x.1)) > self.patience => self.join = None,
                _ => {}
            }
            return (p, None);
        }
        if moved {
            if let Some(b) = self.began.take() {
                self.lead = since(b).as_secs_f64().clamp(0.02, 1.0);
            }
            return (dev, None);
        }
        let dead = self.beat.is_some_and(|x| since(x.1) > self.patience) && since(moved_at) > self.patience;
        if dead || since(moved_at) > HUNGRY {
            logw!("sound", "{}; playing on without it", if dead { "the audio device does not run" } else { "the sound is not ready" });
            self.wall = Some((dev, now));
        }
        (dev, None)
    }
}
/// The player counts whole samples, and a frame of 59.94 or 29.97 begins between two: two starts of five came out just before their frame, which
/// showed (and decoded) the frame in front of the playhead. Where it started is where it started; afterwards a position lies in the middle of its
/// sample.
fn between_samples(dev: Time, from: Time, rate: u32) -> Time {
    let sample = Time::from_scale(1, rate as i64);
    if (dev - from).abs() <= sample { from } else { dev + sample / 2 }
}
#[derive(Default)]
struct State {
    watch: Watch,
    /// Where it was started.
    from: Time,
    speed: f64,
    seq: Id,
    /// Between `start` and `stop`: the player's clock is the position.
    on: bool,
    looped: Option<(Time, Time)>,
}
struct Clock {
    sound: Arc<Sound>,
    who: u32,
    st: Ranked<{ rank::SOUND }, State>,
    /// The position that was answered last, and when; None while there is none to go on from. Whoever asks while another thread holds `st` (it
    /// may have lost the processor) goes on from here.
    shown: ArcSwapOption<Shown>,
}
struct Shown {
    t: Time,
    at: Instant,
    speed: f64,
    looped: Option<(Time, Time)>,
    /// `Player::turns` before it was asked.
    turns: u64,
}
/// Where a position that went on from `from` is in a loop: it comes back to the beginning at its end.
fn wrapped(p: Time, from: Time, looped: Option<(Time, Time)>, speed: f64) -> Time {
    match looped {
        Some((a, e)) if e > a && speed > 0.0 && p >= e && from < e => a + Time((p - a).0 % (e - a).0),
        _ => p.max(Time::ZERO),
    }
}
/// An older answer is not gone on from: the holder is stuck, then the others may wait.
const FRESH: Duration = Duration::from_millis(100);
impl Shown {
    fn now(&self) -> Option<Time> {
        self.then(0.0)
    }
    /// The same in so many seconds.
    fn then(&self, ahead: f64) -> Option<Time> {
        let d = self.at.elapsed();
        (d < FRESH).then(|| wrapped(self.t + Time::from_secs((d.as_secs_f64() + ahead) * self.speed), self.t, self.looped, self.speed))
    }
}
impl Clock {
    fn mine(&self) -> Option<&Arc<Player>> {
        self.sound.opened().filter(|_| self.sound.owner.load(Acquire) == self.who)
    }
}
impl MasterClock for Clock {
    fn start(&self, seq: &SequenceRef, p: &ProjectRef, t: Time, speed: f64) {
        let Some(pl) = self.sound.player() else { return };
        self.sound.quieten(self.who);
        let _turn = self.sound.take(self.who);
        pl.set_project(p, seq);
        // let go of when the player plays: until then its clock is where it was before, and nobody is answered from there
        let mut st = self.st.lock();
        (st.speed, st.seq, st.on, st.from) = (speed, seq.id, true, t);
        self.shown.store(None);
        st.watch.start(t, pl.callbacks(), Instant::now(), pl.output_latency(), self.sound.stalled.load(Relaxed));
        pl.set_loop(st.looped);
        #[cfg(test)]
        if let Some(f) = &*self.sound.about_to_play.lock() {
            f()
        }
        pl.play(t, speed);
    }
    fn stop(&self) {
        let _turn = self.sound.turn.lock();
        if let Some(pl) = self.mine() {
            pl.pause();
        }
        let mut st = self.st.lock();
        st.on = false;
        self.shown.store(None);
    }
    fn seek(&self, t: Time) {
        let _turn = self.sound.turn.lock();
        let mut st = self.st.lock();
        if let Some(pl) = self.mine().filter(|_| st.on) {
            st.from = t;
            self.shown.store(None);
            st.watch.start(t, pl.callbacks(), Instant::now(), pl.output_latency(), self.sound.stalled.load(Relaxed));
            pl.play(t, st.speed);
        }
    }
    fn scrub(&self, p: &ProjectRef, seq: &SequenceRef, t: Time) {
        let Some(pl) = self.sound.player() else { return };
        self.sound.quieten(self.who);
        let _turn = self.sound.take(self.who);
        self.st.lock().seq = seq.id;
        pl.set_project(p, seq);
        pl.scrub(t);
    }
    fn set_loop(&self, range: Option<(Time, Time)>) {
        {
            let mut st = self.st.lock();
            st.looped = range;
            self.shown.store(None);
        }
        if let Some(pl) = self.mine() {
            pl.set_loop(range)
        }
    }
    fn set_speed(&self, speed: f64, at: Time) {
        if let Some(pl) = self.mine().filter(|_| self.st.lock().on) {
            pl.set_speed(speed, at)
        }
    }
    fn speed_is(&self, speed: f64) -> bool {
        let Some(pl) = self.mine() else { return true };
        let heard = pl.speed();
        {
            let mut st = self.st.lock();
            if !st.on {
                return true;
            }
            let was = st.speed;
            st.watch.turn(was, Instant::now());
            st.speed = speed;
            self.shown.store(None);
            // it plays on without the sound, which comes in at this speed
            if st.watch.wall.is_some() {
                return true;
            }
        }
        if heard == speed {
            return true;
        }
        pl.set_speed(speed, pl.clock().0);
        false
    }
    fn heard_at(&self, host: u64) -> Option<Time> {
        let pl = self.mine().filter(|p| !self.sound.none() && p.output_latency().is_some())?;
        let st = self.st.lock();
        (st.on && st.watch.wall.is_none() && st.watch.began.is_none()).then(|| pl.position_at(host))
    }
    fn position(&self) -> Option<Time> {
        // the player's clock stands at the start until the first sample is heard; without a player the wall clock runs
        let pl = self.mine()?;
        // another thread asks at the same moment: its answer, gone on, unless the sound has begun again since then
        let st = self.st.try_lock();
        if let Some(t) = st.is_none().then(|| self.shown.load().as_ref().filter(|s| s.turns == pl.turns()).and_then(|s| s.now())).flatten() {
            return Some(t);
        }
        let mut st = st.unwrap_or_else(|| self.st.lock());
        if !st.on {
            return None;
        }
        let (speed, looped) = (st.speed, st.looped);
        let (turns, runs) = (pl.turns(), pl.runs());
        let dev = between_samples(pl.clock().0, st.from, PlayerConfig::default().rate);
        let b = Beat { dev, callbacks: pl.callbacks(), now: Instant::now() };
        let (t, back) = st.watch.position(b, speed, looped);
        // before the first sample is heard the position stands
        let stands = st.watch.began.is_some() || !runs && st.watch.wall.is_none();
        self.shown.store(Some(Arc::new(Shown { t, at: b.now, speed: if stands { 0.0 } else { speed }, looped, turns })));
        let stalled = st.watch.wall.is_some();
        drop(st);
        self.sound.set_stalled(stalled);
        if let Some(t) = back {
            let _turn = self.sound.turn.lock();
            if self.st.lock().on && self.mine().is_some() {
                pl.play(t, speed)
            }
        }
        Some(t)
    }
    fn position_at(&self, host: u64) -> Option<Time> {
        let pl = self.mine()?;
        let ahead = host.saturating_sub(pn_audio::device::host_time_ns()) as f64 * 1e-9;
        let Some(st) = self.st.try_lock() else {
            // (as `position` of who asks while another thread does)
            return self.shown.load().as_ref().filter(|s| s.turns == pl.turns()).and_then(|s| s.then(ahead));
        };
        match st.watch.wall {
            _ if !st.on => None,
            Some((t, at)) => Some(wrapped(t + Time::from_secs((at.elapsed().as_secs_f64() + ahead) * st.speed), t, st.looped, st.speed)),
            None => Some(between_samples(pl.position_then(host), st.from, PlayerConfig::default().rate)),
        }
    }
    fn rested(&self, p: &ProjectRef, seq: &SequenceRef, t: Time, speed: f64, may: &(dyn Fn(&Path) -> bool + Sync)) {
        self.sound.prepare(p, seq, t, speed, may)
    }
    fn project_changed(&self, p: &ProjectRef) {
        let Some(pl) = self.mine() else { return };
        let id = self.st.lock().seq;
        // (what plays is read: one of that number that is not is of another film)
        if let Some(s) = p.sequences.read_get(&id) {
            pl.set_project(p, s)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Sound that takes for ever to conform.
    struct Slow;
    impl pn_media::AudioAsset for Slow {
        fn sample_rate(&self) -> u32 {
            48000
        }
        fn channels(&self) -> u32 {
            2
        }
        fn frames(&self) -> i64 {
            48000 * 60
        }
        fn ready(&self) -> i64 {
            0
        }
        fn read(&self, _: i64, out: &mut [f32]) {
            out.fill(0.0)
        }
        fn wait_ready(&self, up_to: i64) -> Result<()> {
            self.wait_until(up_to, &|| false)
        }
        fn wait_until(&self, up_to: i64, stop: &dyn Fn() -> bool) -> Result<()> {
            let t = Instant::now();
            while up_to > 0 && !stop() && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            ensure!(!stop(), "cancelled");
            Ok(())
        }
        fn peaks(&self, _: u32, _: u32, _: i64, _: i64, _: &mut Vec<[f32; 2]>) {}
        fn peak_levels(&self) -> u32 {
            1
        }
    }
    /// Slow to conform, or already to open.
    fn slow(p: &std::path::Path, _: u32, _: u32) -> Result<Arc<dyn pn_media::AudioAsset>> {
        if p.ends_with("open.wav") {
            std::thread::sleep(Duration::from_secs(20));
        }
        Ok(Arc::new(Slow))
    }
    #[test]
    fn a_render_that_waits_for_sound_can_be_cancelled() {
        use crate::export::{ExportSettings, Kind};
        let dir = std::env::temp_dir().join(format!("pn-slow-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, lufs, frames) in [("conform.wav", None, true), ("conform.wav", Some(-14.0), false), ("open.wav", None, false)] {
            let mut p = Project::default();
            let info = MediaInfo { duration: Time::SECOND * 60, audio: vec![AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 60, ..Default::default() }], ..Default::default() };
            let m = p.new_id();
            p.add_media(MediaItem { id: m, name: name.into(), path: format!("/nowhere/{name}"), info, ..Default::default() });
            let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND * 60, ..Default::default() };
            let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
            p.add_sequence(Sequence { rate: FrameRate::new(25, 1), audio: vec![Arc::new(t)], ..Default::default() });
            let e = crate::Engine::with(Document::new(p));
            let s = Arc::new(Sound { assets: Arc::new(MediaAssets::opening_with(slow)), ..Default::default() });
            e.exporter.set_mix(s.mix_factory());
            e.exporter.set_assets(s.assets.clone());
            let set = ExportSettings { kind: Kind::AudioOnly, audio: pn_media::AudioCodec::Pcm24, loudness_lufs: lufs, ..Default::default() };
            let id = e.exporter.add(0, dir.join("a.wav").to_str().unwrap(), set, None).unwrap();
            let state = || e.exporter.list().iter().find(|j| j.id == id).map(|j| (j.state, j.error.clone())).unwrap();
            let t = Instant::now();
            while state().0 != JobState::Running {
                assert!(t.elapsed() < Duration::from_secs(10), "{:?}", state());
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(400));
            assert_eq!(state().0, JobState::Running, "{name}");
            let t = Instant::now();
            // the person, or the end of the process
            if frames {
                e.exporter.cancel(id);
            } else {
                assert!(e.exporter.shutdown(Duration::from_secs(5)), "{name} {lufs:?}");
            }
            let st = e.exporter.wait(id, Duration::from_secs(10)).unwrap();
            assert_eq!(st.state, JobState::Cancelled, "{name} {lufs:?}: {}", st.error);
            // (one that waited for the sound would end after its 20 s; threads of a busy Mac may take a second to have their turn)
            assert!(t.elapsed() < Duration::from_secs(5), "{name} {lufs:?}: {:?}", t.elapsed());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A device played by hand: position, callbacks and time.
    struct Rig {
        w: Watch,
        t0: Instant,
        calls: u64,
    }
    impl Rig {
        fn new(t: f64, latency: f64) -> Rig {
            let t0 = Instant::now();
            let mut w = Watch::default();
            w.start(Time::from_secs(t), 0, t0, Some(latency), false);
            Rig { w, t0, calls: 0 }
        }
        /// After `ms`: the device stands at `dev` and has run (`alive`) or not since the last look.
        fn at(&mut self, ms: u64, dev: f64, alive: bool, speed: f64, looped: Option<(Time, Time)>) -> (f64, Option<f64>) {
            self.calls += alive as u64;
            let b = Beat { dev: Time::from_secs(dev), callbacks: self.calls, now: self.t0 + Duration::from_millis(ms) };
            let (p, back) = self.w.position(b, speed, looped);
            let round = |t: Time| (t.secs() * 1e6).round() / 1e6;
            (round(p), back.map(round))
        }
    }
    #[test]
    fn a_device_that_stands_still_does_not_stop_the_picture() {
        let mut r = Rig::new(2.0, 0.0);
        // waiting for the first sample, then running
        assert_eq!(r.at(90, 2.0, true, 1.0, None), (2.0, None));
        assert_eq!(r.at(100, 2.01, true, 1.0, None), (2.01, None));
        assert_eq!(r.at(700, 2.61, true, 1.0, None), (2.61, None));
        // it hangs: after the wait the wall clock goes on from where the picture stood, without a jump
        assert_eq!(r.at(1300, 2.61, false, 1.0, None), (2.61, None));
        assert_eq!(r.at(1401, 2.61, false, 1.0, None), (2.61, None));
        assert_eq!(r.at(1501, 2.61, false, 1.0, None), (2.71, None));
        assert_eq!(r.at(2401, 2.61, false, 1.0, None), (3.61, None));
        // it comes back: the sound starts again ahead of the picture by what its start took, and the picture does not wait for it
        let lead = 0.1;
        assert_eq!(r.at(2501, 2.62, true, 1.0, None), (3.71, Some(3.71 + lead)));
        assert_eq!(r.at(2541, 3.81, true, 1.0, None), (3.75, None));
        assert_eq!(r.at(2591, 3.81, true, 1.0, None), (3.8, None));
        assert_eq!(r.at(2611, 3.82, true, 1.0, None), (3.82, None), "both are there: the device leads again");
        assert_eq!(r.at(2711, 3.92, true, 1.0, None), (3.92, None));
    }
    #[test]
    fn a_device_that_comes_back_and_dies_again_is_asked_again() {
        let mut r = Rig::new(0.0, 0.0);
        assert_eq!(r.at(701, 0.0, false, 1.0, None).0, 0.0);
        assert_eq!(r.at(1701, 0.0, false, 1.0, None).0, 1.0);
        let (_, from) = r.at(1801, 0.01, true, 1.0, None);
        let from = from.unwrap();
        // the new start is never heard; the picture goes on, and the next sign of life starts it again
        assert_eq!(r.at(1901, from, false, 1.0, None).0, 1.2);
        assert_eq!(r.at(2801, from, false, 1.0, None), (2.1, None));
        assert!(r.at(2901, from + 0.02, true, 1.0, None).1.is_some());
    }
    #[test]
    fn a_slow_start_is_not_a_dead_device() {
        // a Bluetooth device: asks for audio, but the first sample is heard late
        let mut r = Rig::new(5.0, 0.25);
        for ms in (50..3500).step_by(50) {
            assert_eq!(r.at(ms, 5.0, true, 1.0, None), (5.0, None), "{ms}");
        }
        assert_eq!(r.at(3500, 5.02, true, 1.0, None), (5.02, None));
        // one that has to wake up first does not even ask for two and a half seconds
        let mut r = Rig::new(5.0, 0.25);
        assert_eq!(r.at(2500, 5.0, false, 1.0, None), (5.0, None));
        assert_eq!(r.at(2600, 5.0, true, 1.0, None), (5.0, None));
        assert_eq!(r.at(2900, 5.05, true, 1.0, None), (5.05, None));
        // built in speakers are given up sooner, and at once when they were dead a moment ago
        assert!(patience(0.02, false) < Duration::from_millis(900));
        assert!(patience(0.25, false) >= Duration::from_millis(2600));
        assert_eq!(patience(0.25, true), Duration::from_millis(300));
        // files that take forever do not stop the picture for good
        let mut r = Rig::new(1.0, 0.0);
        for ms in (100..4000).step_by(100) {
            assert_eq!(r.at(ms, 1.0, true, 1.0, None).0, 1.0);
        }
        r.at(4100, 1.0, true, 1.0, None);
        assert_eq!(r.at(5100, 1.0, true, 1.0, None).0, 2.0);
    }
    #[test]
    fn the_wall_clock_knows_speed_and_loop() {
        let mut r = Rig::new(3.0, 0.0);
        r.at(701, 3.0, false, -2.0, None);
        assert_eq!(r.at(1201, 3.0, false, -2.0, None).0, 2.0);
        assert_eq!(r.at(9201, 3.0, false, -2.0, None).0, 0.0);
        let l = Some((Time::from_secs(1.0), Time::from_secs(2.0)));
        let mut r = Rig::new(1.0, 0.0);
        r.at(701, 1.0, false, 1.0, l);
        assert_eq!(r.at(2201, 1.0, false, 1.0, l).0, 1.5);
    }
    /// Another speed while the wall clock runs: the place does not jump, and it goes on as fast as it is told.
    #[test]
    fn the_wall_clock_takes_another_speed() {
        let mut r = Rig::new(1.0, 0.0);
        r.at(701, 1.0, false, 1.0, None);
        let (p, _) = r.at(1701, 1.0, false, 1.0, None);
        r.w.turn(1.0, r.t0 + Duration::from_millis(1701));
        assert_eq!(r.at(1701, 1.0, false, 4.0, None).0, p);
        assert_eq!(r.at(2201, 1.0, false, 4.0, None).0, p + 2.0);
        // a device that runs has a clock of its own
        let mut r = Rig::new(1.0, 0.0);
        r.at(100, 1.1, true, 1.0, None);
        r.w.turn(1.0, r.t0 + Duration::from_millis(100));
        assert_eq!(r.at(200, 1.5, true, 4.0, None).0, 1.5);
    }
    /// The player is told, and asked whether it plays so: what is not heard yet is asked for at once, what is not playing is left alone.
    #[test]
    fn the_player_is_told_of_another_speed() {
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, ..Default::default() });
        let seq = p.seq(id).unwrap().clone();
        let p: ProjectRef = Arc::new(p);
        let s = Arc::new(Sound::default());
        s.set_silent();
        let c = Clock { sound: s.clone(), who: 1, st: Ranked::default(), shown: ArcSwapOption::empty() };
        // before it plays there is nothing to ask
        assert!(c.speed_is(2.0));
        c.start(&seq, &p, Time::from_secs(1.0), 1.0);
        let pl = s.player().unwrap();
        assert!(c.speed_is(1.0) && pl.speed() == 1.0);
        let until = |what: &str, f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(2))
            }
        };
        // from a place on; then the player says that it is so
        c.set_speed(4.0, Time::from_secs(1.3));
        until("from there on", &|| pl.speed() == 4.0);
        assert!(c.position().is_some_and(|t| t >= Time::from_secs(1.0)));
        // at once
        until("it is asked until it is so", &|| c.speed_is(2.0));
        assert!(pl.speed() == 2.0 && c.st.lock().speed == 2.0);
        c.stop();
        c.set_speed(8.0, Time::ZERO);
        std::thread::sleep(Duration::from_millis(60));
        assert!(pl.speed() == 2.0 && c.speed_is(3.0));
    }
    /// The sound begins again while it plays (another offset of the device): who asks while another thread holds the state is not answered from the clock as it
    /// was before, nor as if it went on already. The position never goes back.
    #[test]
    fn the_position_stands_while_the_sound_begins_again() {
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, ..Default::default() });
        let seq = p.seq(id).unwrap().clone();
        let p: ProjectRef = Arc::new(p);
        let s = Arc::new(Sound::default());
        s.set_silent();
        let c = Clock { sound: s.clone(), who: 1, st: Ranked::default(), shown: ArcSwapOption::empty() };
        c.start(&seq, &p, Time::from_secs(1.0), 1.0);
        let t = Instant::now();
        while c.position().unwrap() < Time::from_secs(1.1) {
            assert!(t.elapsed() < Duration::from_secs(20), "it does not move");
            std::thread::sleep(Duration::from_millis(2))
        }
        // (the picture waits so long for the sound)
        s.set_offsets([(String::new(), 400.0)].into());
        // asked at the moment at which another holds it: what was answered before is of the start before, then of one that is not heard yet
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(30));
            let (a, b) = std::thread::scope(|x| {
                let held = c.st.lock();
                let asks = x.spawn(|| c.position().unwrap());
                std::thread::sleep(Duration::from_millis(20));
                drop(held);
                (asks.join().unwrap(), c.position().unwrap())
            });
            assert!(b >= a, "it goes back: {} {}", a.secs(), b.secs())
        }
        c.stop()
    }
    /// Whoever asks for the position while another thread holds the state (it may have lost the processor) is answered, close to the truth.
    #[test]
    fn the_position_does_not_wait_for_who_holds_the_state() {
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, ..Default::default() });
        let seq = p.seq(id).unwrap().clone();
        let p: ProjectRef = Arc::new(p);
        let s = Arc::new(Sound::default());
        s.set_silent();
        let c = Arc::new(Clock { sound: s.clone(), who: 1, st: Ranked::default(), shown: ArcSwapOption::empty() });
        c.start(&seq, &p, Time::from_secs(1.0), 1.0);
        let from = c.position().expect("a position");
        let held = c.st.lock();
        let (tx, rx) = std::sync::mpsc::channel();
        let asks = c.clone();
        std::thread::spawn(move || {
            let v: Vec<Option<Time>> = (0..20).map(|_| asks.position()).collect();
            let _ = tx.send(v);
        });
        let v = rx.recv_timeout(Duration::from_secs(20)).expect("it waited for the state");
        let t: Vec<Time> = v.into_iter().map(|t| t.expect("a position")).collect();
        assert!(t.windows(2).all(|w| w[1] >= w[0]), "it never steps back");
        assert!(t[0] >= from && *t.last().unwrap() < from + Time::from_secs(5.0));
        drop(held);
        // it goes on from the last answer at its speed, but not from one that is old
        let s = |speed, ago: u64| Shown { t: Time::SECOND, at: Instant::now() - Duration::from_millis(ago), speed, looped: None, turns: 0 }.now();
        assert_eq!(s(0.0, 20), Some(Time::SECOND));
        assert!(s(1.0, 20).is_some_and(|t| t > Time::SECOND && t < Time::SECOND + Time::from_secs(0.1)));
        assert!(s(-1.0, 20).is_some_and(|t| t < Time::SECOND));
        assert_eq!(s(1.0, 101), None);
        // in a loop it comes back to the beginning at the end, like the answer itself
        let end = Time::SECOND + Time::from_secs(0.01);
        let l = Shown { t: Time::SECOND, at: Instant::now() - Duration::from_millis(20), speed: 1.0, looped: Some((Time::from_secs(0.2), end)), turns: 0 }.now();
        assert!(l.is_some_and(|t| t >= Time::from_secs(0.2) && t < Time::from_secs(0.4)), "{l:?}");
        c.stop();
        assert!(c.position().is_none());
    }
    /// While the player is being told where to play, whoever asks for the position does not get the old place, and does not leave it behind for the
    /// others.
    #[test]
    fn nobody_is_answered_from_where_it_played_before() {
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, ..Default::default() });
        let seq = p.seq(id).unwrap().clone();
        let p: ProjectRef = Arc::new(p);
        let s = Arc::new(Sound::default());
        s.set_silent();
        let c = Arc::new(Clock { sound: s.clone(), who: 1, st: Ranked::default(), shown: ArcSwapOption::empty() });
        c.start(&seq, &p, Time::from_secs(1.0), 1.0);
        c.position().expect("a position");
        c.stop();
        // somebody asks in between, and is answered there if that does not have to wait. (If it has to, this is over after a moment: nothing depends
        // on how long.)
        let (tx, rx) = std::sync::mpsc::channel();
        let asks = c.clone();
        *s.about_to_play.lock() = Some(Box::new(move || {
            let (asks, tx, (done, over)) = (asks.clone(), tx.clone(), std::sync::mpsc::channel());
            std::thread::spawn(move || {
                let _ = tx.send(asks.position());
                let _ = done.send(());
            });
            let _ = over.recv_timeout(Duration::from_millis(300));
        }));
        let from = Time::from_secs(100.0);
        c.start(&seq, &p, from, 1.0);
        let left = c.shown.load_full().map(|x| x.t);
        assert!(left.is_none_or(|t| t >= from), "left behind for the others: {left:?}");
        let between = rx.recv_timeout(Duration::from_secs(20)).expect("an answer");
        assert!(between.is_none_or(|t| t >= from), "answered in between: {between:?}");
        assert!(c.position().is_some_and(|t| t >= from));
        c.stop();
    }
    #[test]
    fn playing_begins_with_the_frame_under_the_playhead() {
        for r in [FrameRate::new(60000, 1001), FrameRate::new(30000, 1001), FrameRate::new(24000, 1001), FrameRate::new(25, 1)] {
            let mut p = Project::default();
            let id = p.add_sequence(Sequence { rate: r, width: 64, height: 36, ..Default::default() });
            let gap = Clip { id: 900, kind: ClipKind::Generator, generator: "solid".into(), dur: r.from_frame(400), ..Default::default() };
            p.seq_mut(id).unwrap().video.push(Arc::new(Track { id: 901, clips: vec![Arc::new(gap)], ..Default::default() }));
            let e = crate::Engine::with(Document::new(p));
            e.sound.set_silent();
            for f in (0..40).chain([188, 263]) {
                e.playback.seek(r.from_frame(f), false);
                e.playback.play(1.0);
                let first = r.to_frame(e.playback.position());
                assert!((f..f + 30).contains(&first), "{} of {f} at {}", first, r.fps());
                // also when it plays already
                e.playback.seek(r.from_frame(f + 1), false);
                let next = r.to_frame(e.playback.position());
                assert!((f + 1..f + 31).contains(&next), "{next} of {} at {}", f + 1, r.fps());
                e.playback.pause();
            }
        }
        // it runs on without a step, forwards and backwards, and wraps into a frame and not in front of it
        let (from, s) = (Time::from_secs(1.0) + Time(7), Time::from_scale(1, 48000));
        let mut last = from;
        for k in 0..50 {
            let t = between_samples(Time::SECOND + s * k, from, 48000);
            assert!(t >= last && t - last < s * 3, "{k}");
            last = t;
        }
        for k in 1..50 {
            assert!(between_samples(Time::SECOND - s * k, from, 48000) < between_samples(Time::SECOND - s * (k - 1), from, 48000) || k == 1);
        }
    }
    #[test]
    fn one_side_is_heard_at_a_time() {
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { width: 64, height: 36, ..Default::default() });
        let gap = Clip { id: 900, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::from_secs(60.0), ..Default::default() };
        p.seq_mut(id).unwrap().video.push(Arc::new(Track { id: 901, clips: vec![Arc::new(gap)], ..Default::default() }));
        let e = crate::Engine::with(Document::new(p));
        e.sound.set_silent();
        e.playback.play(1.0);
        assert!(e.playback.is_playing());
        // the source takes the sound: the timeline stands still where it was
        e.source.play(1.0);
        assert!(e.source.is_playing() && !e.playback.is_playing());
        let t = e.playback.position();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(e.playback.position(), t);
        e.playback.play(1.0);
        assert!(e.playback.is_playing() && !e.source.is_playing());
        // so does dragging the playhead of the other side
        e.source.seek(Time::from_secs(2.0), true);
        assert!(!e.playback.is_playing());
        // without sound nothing is taken
        e.playback.play(1.0);
        e.source.seek(Time::from_secs(3.0), false);
        assert!(e.playback.is_playing());
        e.playback.pause();
        assert!(!e.sound.stalled());
    }
}
