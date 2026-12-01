//! Voice recording: rolls the timeline, records an input, and puts the take where it was spoken, as one undoable step. Takes are never lost:
//! every one stays in the media pool and knows where it belongs, so another one can be chosen at any time.
use crate::playback::Playback;
use crate::sound::Sound;
use parking_lot::Mutex;
use pn_audio::device::host_time_ns;
use pn_audio::device::input::plays_into_the_room;
use pn_audio::record::{Fake, InputState, Recorded, Recorder, Source};
use pn_base::*;
use pn_model::edit::{PlaceMode, SourceSpec, place};
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Duration;

/// Facts a take carries in its metadata.
pub const T0: &str = "take.start";
pub const TRACK: &str = "take.track";
pub const SEQ: &str = "take.timeline";
pub const NUMBER: &str = "take.number";

#[derive(Clone)]
pub struct Plan {
    pub seq: Id,
    pub track: Id,
    /// Punch in; the clip begins here. What was recorded before (the pre-roll) is a handle of it.
    pub at: Time,
    /// Punch out; None = until it is stopped.
    pub until: Option<Time>,
    /// Seconds that play before the punch in.
    pub preroll: f64,
    /// Beeps before the punch in, and seconds between them.
    pub count: u32,
    pub beat: f64,
    /// Identifier of the input device, "" = the system's default.
    pub device: String,
    /// The input is heard while recording.
    pub monitor: bool,
    /// Folder for the file.
    pub dir: PathBuf,
    pub name: String,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    /// Waits for the first beep.
    CountIn,
    /// Rolls before the punch in (recording already).
    PreRoll,
    Recording,
    Finishing,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    pub phase: Phase,
    pub input: Option<InputState>,
    /// Seconds to the punch in (negative: since).
    pub to_go: f64,
    /// Beeps that are still to come.
    pub beats_left: u32,
    pub monitoring: bool,
    /// The input was taken out of the output because it fed back.
    pub feedback_cut: bool,
    pub last: Option<Take>,
    pub error: String,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Take {
    pub media: Id,
    pub clip: Id,
    pub track: Id,
    pub number: u32,
    pub path: String,
    pub start: Time,
    pub dur: Time,
    /// Timeline time of the file's first sample.
    pub file_start: Time,
    pub lost_frames: u64,
    pub clipped: u64,
}
#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    stop: AtomicBool,
    cancel: AtomicBool,
}
pub struct VoiceOver {
    doc: Arc<Document>,
    sound: Arc<Sound>,
    playback: Arc<Playback>,
    sh: Arc<Shared>,
    run: Mutex<Option<std::thread::JoinHandle<()>>>,
    fake: Mutex<Option<Arc<Fake>>>,
    /// Input device where a recording names none, "" = the system's default.
    input: Mutex<String>,
}
impl VoiceOver {
    pub fn new(doc: Arc<Document>, sound: Arc<Sound>, playback: Arc<Playback>) -> VoiceOver {
        VoiceOver { doc, sound, playback, sh: Arc::default(), run: Mutex::new(None), fake: Mutex::new(None), input: Mutex::default() }
    }
    /// Tests: recordings come from here and never from a device.
    pub fn set_fake(&self, f: Option<Arc<Fake>>) {
        *self.fake.lock() = f
    }
    /// The input device of recordings that name none; "" follows the system.
    pub fn set_input(&self, uid: &str) {
        *self.input.lock() = uid.into()
    }
    /// What a recording that names this device is made with.
    pub fn source(&self, named: &str) -> Source {
        let own = self.input.lock().clone();
        match (named, &own) {
            ("", o) if o.is_empty() => Source::Default,
            ("", o) => Source::Uid(o.clone()),
            (n, _) => Source::Uid(n.into()),
        }
    }
    pub fn status(&self) -> Status {
        let mut s = self.sh.status.lock().clone();
        s.feedback_cut = self.sound.opened().is_some_and(|p| p.listen().howled());
        s
    }
    pub fn busy(&self) -> bool {
        self.sh.status.lock().phase != Phase::Idle
    }
    /// Why the input must not be heard on this output; None = it may.
    pub fn monitor_problem(&self) -> Option<&'static str> {
        if self.fake.lock().is_some() {
            return None;
        }
        plays_into_the_room(&self.sound.device()).then_some("the output is a loudspeaker: the microphone would pick up its own sound (use headphones)")
    }
    pub fn start(&self, plan: Plan) -> Result<()> {
        ensure!(!self.busy(), "a recording is running");
        if let Some(t) = self.run.lock().take() {
            let _ = t.join();
        }
        let (opened, p) = self.doc.here();
        let s = p.seq(plan.seq).context("no such timeline")?;
        let t = s.audio.iter().find(|t| t.id == plan.track).context("that is not an audio track")?;
        ensure!(!t.locked, "track {} is locked", s.track_label(t.id));
        ensure!(plan.until.is_none_or(|u| u > plan.at), "the punch out is not behind the punch in");
        ensure!((0.0..=30.0).contains(&plan.preroll) && plan.count <= 16 && (0.2..=4.0).contains(&plan.beat), "pre-roll 0 to 30 s, up to 16 beeps, 0.2 to 4 s apart");
        if plan.monitor && let Some(why) = self.monitor_problem() {
            bail!("the input cannot be monitored: {why}");
        }
        // tests and servers have no microphone
        ensure!(self.fake.lock().is_some() || !self.sound.is_silent(), "recording is off here: sound devices are not used (POUNCE_AUDIO=null)");
        let player = self.sound.player().context("there is no audio output to roll the timeline with")?.clone();
        let src = match &*self.fake.lock() {
            Some(f) => Source::Fake(f.clone()),
            None => self.source(&plan.device),
        };
        let mut rec = Recorder::open(&src, player.listen().clone())?;
        std::fs::create_dir_all(&plan.dir).with_context(|| format!("cannot make the folder {}", plan.dir.display()))?;
        let path = free_name(&plan.dir, &plan.name);
        rec.start(&path)?;
        player.listen().set_input(if plan.monitor { 1.0 } else { 0.0 });
        self.sh.stop.store(false, Release);
        self.sh.cancel.store(false, Release);
        *self.sh.status.lock() = Status { phase: Phase::CountIn, monitoring: plan.monitor, beats_left: plan.count, ..Default::default() };
        let (doc, playback, sh) = (self.doc.clone(), self.playback.clone(), self.sh.clone());
        let t = std::thread::Builder::new().name("voice-over".into()).spawn(move || {
            let end = roll(&plan, &mut rec, &player, &playback, &doc, &sh);
            player.listen().set_input(0.0);
            player.listen().no_beeps();
            sh.status.lock().phase = Phase::Finishing;
            let cancelled = sh.cancel.load(Acquire);
            let r = rec.stop();
            drop(rec);
            let r = match r {
                _ if cancelled => {
                    let _ = std::fs::remove_file(&path);
                    Ok(None)
                }
                Ok(r) => keep(&plan, &r, end, &doc, opened).map(Some),
                Err(e) => Err(e),
            };
            let mut s = sh.status.lock();
            match r {
                Ok(t) => s.last = t,
                Err(e) => {
                    logw!("audio", "recording: {e:#}");
                    s.error = format!("{e:#}")
                }
            }
            s.phase = Phase::Idle;
            s.input = None;
        })?;
        *self.run.lock() = Some(t);
        Ok(())
    }
    /// Ends the recording and waits until the take is on the timeline.
    pub fn stop(&self) -> Result<Option<Take>> {
        self.end(false)
    }
    /// Ends the recording; nothing of it is kept.
    pub fn cancel(&self) -> Result<()> {
        self.end(true).map(|_| ())
    }
    fn end(&self, cancel: bool) -> Result<Option<Take>> {
        self.sh.cancel.store(cancel, Release);
        self.sh.stop.store(true, Release);
        if let Some(t) = self.run.lock().take() {
            let _ = t.join();
        }
        let s = self.sh.status.lock();
        ensure!(s.error.is_empty(), "{}", s.error);
        Ok(s.last.clone())
    }
    /// Waits for a recording that ends by itself (punch out).
    pub fn wait(&self) -> Result<Option<Take>> {
        if let Some(t) = self.run.lock().take() {
            let _ = t.join();
        }
        let s = self.sh.status.lock();
        ensure!(s.error.is_empty(), "{}", s.error);
        Ok(s.last.clone())
    }
}
impl Drop for VoiceOver {
    fn drop(&mut self) {
        self.sh.stop.store(true, Release);
        if let Some(t) = self.run.get_mut().take() {
            let _ = t.join();
        }
    }
}
fn free_name(dir: &std::path::Path, name: &str) -> PathBuf {
    let clean: String = name.chars().map(|c| if matches!(c, '/' | ':' | '\\') || c.is_control() { '-' } else { c }).collect();
    let name = if clean.trim().is_empty() { "Voice" } else { clean.trim() };
    (1..).map(|n| dir.join(format!("{name} {n:02}.wav"))).find(|p| !p.exists()).unwrap_or_else(|| dir.join("Voice.wav"))
}
/// What is known about time when a recording ends.
struct End {
    /// Timeline position minus host time, in seconds.
    map: f64,
    /// Where the take ends on the timeline.
    until: Option<Time>,
}
fn roll(plan: &Plan, rec: &mut Recorder, player: &Arc<pn_audio::Player>, playback: &Arc<Playback>, doc: &Arc<Document>, sh: &Shared) -> End {
    let ns = 1e-9;
    let lead = plan.preroll.max(plan.count as f64 * plan.beat);
    let from = Time::from_secs((plan.at.secs() - lead).max(0.0));
    let wait = (lead - (plan.at - from).secs()).max(0.0);
    let runs = || doc.snapshot().seq(plan.seq).is_some_and(|s| s.duration() > from);
    let step = (plan.beat * 1e9) as u64;
    let begun = host_time_ns();
    // without pictures or sound to roll, time runs from here
    let mut map = plan.at.secs() - (begun as f64 * ns + lead);
    let mut sure = false;
    if plan.count > 0 && wait > 0.0 {
        let first = begun + ((lead - plan.count as f64 * plan.beat) * 1e9) as u64;
        player.listen().count_in(first, step, plan.count);
    }
    let mut playing = false;
    let mut stopped_early = false;
    loop {
        std::thread::sleep(Duration::from_millis(5));
        let now = host_time_ns();
        if sh.stop.load(Acquire) {
            break;
        }
        if !playing && now as f64 * ns >= begun as f64 * ns + wait && runs() {
            playing = true;
            playback.set_sequence(plan.seq);
            playback.seek(from, false);
            playback.play(1.0);
        }
        if playing && player.is_playing() {
            let (t, host) = player.clock();
            // the clock stands until the first sample is heard
            if t > from + Time(FLICKS / 20) {
                let m = t.secs() - host as f64 * ns;
                if !sure && plan.count > 0 {
                    let at = ((plan.at.secs() - m) * 1e9) as u64;
                    player.listen().count_in(at.saturating_sub(step * plan.count as u64), step, plan.count);
                }
                (map, sure) = (m, true);
            }
        }
        let here = now as f64 * ns + map;
        {
            let mut s = sh.status.lock();
            s.input = Some(rec.state());
            s.to_go = plan.at.secs() - here;
            s.beats_left = if plan.count == 0 { 0 } else { ((s.to_go / plan.beat).ceil().max(0.0) as u32).min(plan.count) };
            s.phase = if here >= plan.at.secs() { Phase::Recording } else if playing { Phase::PreRoll } else { Phase::CountIn };
        }
        if let Some(u) = plan.until
            && rec.reached() as f64 * ns + map >= u.secs() + 0.02
        {
            break;
        }
        // the person paused the timeline (at its end the recording goes on)
        if playing && sure && !playback.is_playing() {
            let end = doc.snapshot().seq(plan.seq).map_or(Time::ZERO, |s| s.duration());
            if Time::from_secs(here) + Time(FLICKS / 4) < end {
                stopped_early = true;
                break;
            }
        }
        if now.saturating_sub(begun) > 3_000_000_000 && now.saturating_sub(rec.reached()) > 3_000_000_000 {
            sh.status.lock().error = "the input device stopped delivering sound; what was recorded until then is kept".into();
            break;
        }
    }
    let here = host_time_ns() as f64 * ns + map;
    if playing {
        playback.pause();
    }
    let until = plan.until.filter(|u| !stopped_early && u.secs() <= here + 0.1).unwrap_or_else(|| Time::from_secs(here.max(0.0)));
    End { map, until: Some(until) }
}
/// The take becomes a media item and a clip.
/// The project that was open when the recording began gets it, no other one; the file is kept in any case.
fn keep(plan: &Plan, r: &Recorded, end: End, doc: &Arc<Document>, opened: u64) -> Result<Take> {
    ensure!(r.frames > 0, "nothing was recorded");
    let t0 = Time::from_secs(r.host as f64 * 1e-9 + end.map);
    let have = t0 + Time::from_scale(r.frames as i64, r.rate as i64);
    let mut item = crate::import::item(&r.path)?;
    let path = item.path.clone();
    let until = end.until.unwrap_or(have).min(have);
    let (take, _) = doc.edit_in(Some(opened), None, "Record voice", "", |p| {
        let seq = p.seq(plan.seq).cloned().context("the timeline is gone; the recording is kept as a file")?;
        let rate = seq.rate;
        let start = rate.snap(plan.at.max(t0 + rate.frame_dur() - Time(1)).max(Time::ZERO));
        let stop = rate.snap_down(until);
        ensure!(stop > start, "the recording ended before the punch in; it is kept as {path}");
        let number = takes(p, plan.seq, plan.track).last().map_or(1, |t| t.1 + 1);
        for (k, v) in [(T0, t0.0.to_string()), (TRACK, plan.track.to_string()), (SEQ, plan.seq.to_string()), (NUMBER, number.to_string())] {
            item.info.meta.insert(k.into(), v);
        }
        item.name = format!("{} take {number}", plan.name);
        item.bin = bin(p);
        let media = p.add_media(item.clone());
        let track = if fits(p, &seq, plan.track, start, stop) { plan.track } else { free(p, plan.seq, start, stop)? };
        let src = SourceSpec { media, want_video: false, want_audio: true, src_in: Some((start - t0).max(Time::ZERO)), src_out: Some(stop - t0), ..Default::default() };
        let placed = place(p, plan.seq, &src, PlaceMode::Overwrite, start, None, Some(track), None)?;
        let clip = *placed.audio.first().context("the take was not placed")?;
        let c = p.clip_mut(plan.seq, clip)?;
        // to the sample, not to the frame of the source
        c.src_in = (start - t0).max(Time::ZERO);
        c.dur = c.dur.min(have - t0 - c.src_in);
        Ok(Take { media, clip, track, number, path: path.clone(), start, dur: c.dur, file_start: t0, lost_frames: r.lost, clipped: r.clipped })
    })?;
    Ok(take)
}
/// Takes of a track: (media, number, start of the file on the timeline), by number.
pub fn takes(p: &Project, seq: Id, track: Id) -> Vec<(Id, u32, Time)> {
    let num = |m: &MediaItem, k: &str| m.info.meta.get(k).and_then(|v| v.parse::<i64>().ok());
    let mut v: Vec<(Id, u32, Time)> = p
        .media
        .values()
        .filter(|m| num(m, SEQ) == Some(seq as i64) && num(m, TRACK) == Some(track as i64))
        .filter_map(|m| Some((m.id, num(m, NUMBER)? as u32, Time(num(m, T0)?))))
        .collect();
    v.sort_by_key(|t| t.1);
    v
}
fn is_take(p: &Project, c: &Clip) -> bool {
    p.media_item(c.media).is_some_and(|m| m.info.meta.contains_key(NUMBER))
}
/// On this track the place is empty, or only holds takes.
fn fits(p: &Project, s: &Sequence, track: Id, a: Time, b: Time) -> bool {
    s.track(track).is_some_and(|t| !t.locked && t.clips.iter().filter(|c| c.start < b && c.end() > a).all(|c| is_take(p, c)))
}
fn free(p: &mut Project, seq: Id, a: Time, b: Time) -> Result<Id> {
    let s = p.seq(seq).cloned().context("no timeline")?;
    if let Some(t) = s.audio.iter().find(|t| !t.locked && t.clips.iter().all(|c| c.start >= b || c.end() <= a) && t.clips.iter().any(|c| is_take(p, c))) {
        return Ok(t.id);
    }
    pn_model::edit::add_track(p, seq, TrackKind::Audio, None, "Voice")
}
fn bin(p: &mut Project) -> Id {
    const NAME: &str = "Voice recordings";
    if let Some(b) = p.bins.iter().find(|b| b.name == NAME && b.parent == 0 && !b.trash) {
        return b.id;
    }
    let id = p.new_id();
    p.bins.push(Bin { id, name: NAME.into(), ..Default::default() });
    id
}
/// Puts another take under a clip: it stays where it is and as long as both takes allow.
pub fn choose(p: &mut Project, seq: Id, clip: Id, media: Id) -> Result<()> {
    let t0 = p.media_item(media).and_then(|m| m.info.meta.get(T0)?.parse::<i64>().ok()).map(Time).with_context(|| format!("media:{media} is not a take"))?;
    let len = p.media_item(media).map_or(Time::ZERO, |m| m.info.audio.first().map_or(m.info.duration, |a| a.duration));
    let on = p.seq(seq).and_then(|s| s.find(clip).map(|f| (f.0.kind, s.track_label(f.0.id))));
    if let Some((kind, label)) = on.filter(|o| o.0 != TrackKind::Audio) {
        bail!("clip:{clip} on {label} is {}: a take goes under a clip of sound", if kind == TrackKind::Video { "a picture" } else { "a subtitle" })
    }
    let c = p.clip_mut(seq, clip)?;
    ensure!(c.kind == ClipKind::Media && c.speed == 1.0 && !c.reverse && c.remap.is_empty(), "the clip was retimed; its takes do not fit any more");
    // a take that begins a little later: the clip begins with it
    let late = (t0 - c.start).max(Time::ZERO);
    ensure!(late < c.dur && c.start + late - t0 < len, "that take was not recorded here");
    (c.start, c.dur, c.key_origin) = (c.start + late, c.dur - late, c.key_origin + late);
    let src = c.start - t0;
    c.media = media;
    c.stream = 0;
    c.src_in = src;
    c.dur = c.dur.min(len - src);
    Ok(())
}

// ------------------------------------------------------------------ prompter
/// One line of the prompter: when, and what.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Line {
    pub at: Option<Time>,
    pub text: String,
}
/// The script of a timeline, else its subtitles.
pub fn script(s: &Sequence) -> Vec<Line> {
    if s.script.trim().is_empty() {
        let sc = schemas::title();
        let subs = s.subs.iter().flat_map(|t| &t.clips).filter(|c| c.enabled);
        return subs.map(|c| Line { at: Some(c.start), text: c.gen_params.text(sc.defs[schemas::tt::TEXT].id).to_string() }).collect();
    }
    s.script
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let l = l.trim();
            let timed = l.strip_prefix('[').and_then(|r| r.split_once(']')).and_then(|(t, rest)| Some((s.rate.parse_timecode(t.trim())?.0, rest)));
            match timed {
                Some((f, rest)) => Line { at: Some(s.rate.from_frame(f)), text: rest.trim().into() },
                None => Line { at: None, text: l.into() },
            }
        })
        .collect()
}
/// Index of the line to speak at `t`: the last one whose time has come.
pub fn current(lines: &[Line], t: Time) -> Option<usize> {
    lines.iter().enumerate().filter(|(_, l)| l.at.is_some_and(|a| a <= t)).map(|x| x.0).next_back()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use std::path::Path;
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-takes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// A timeline with ten seconds of something, and an input that hears a click whenever the timeline passes a whole second.
    fn rig(secs: i64) -> (Arc<Engine>, Arc<Fake>, Id, Id) {
        let mut p = Project { next_id: 100, ..Default::default() };
        let v = Track { id: 5, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * secs, ..Default::default() })], ..Default::default() };
        let a = Track { id: 60, kind: TrackKind::Audio, ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 64, video: if secs > 0 { vec![Arc::new(v)] } else { vec![] }, audio: vec![Arc::new(a)], ..Default::default() });
        p.active_sequence = id;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let f = Fake::new(1, 48000.0);
        e.voice.set_fake(Some(f.clone()));
        (e, f, id, 60)
    }
    /// The microphone: hears a click whenever the player says that a whole second sounds.
    fn mic(e: &Arc<Engine>, f: &Arc<Fake>, stop: &Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
        let (e, f, stop) = (e.clone(), f.clone(), stop.clone());
        std::thread::spawn(move || {
            let t0 = host_time_ns();
            let (rate, block, ch) = (f.rate as u64, f.rate as u64 / 100, f.channels as usize);
            let mut n = 0u64;
            while !stop.load(Acquire) {
                let due = t0 + n * 1_000_000_000 / rate;
                let now = host_time_ns();
                if due + 10_000_000 > now {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                }
                let mut x = vec![0.01f32; block as usize * ch];
                if let Some(p) = e.sound.opened().filter(|p| p.is_playing()) {
                    for (i, v) in x.chunks_exact_mut(ch).enumerate() {
                        let t = p.position_at(due + i as u64 * 1_000_000_000 / rate).secs();
                        if t > 0.5 && t.fract() < 0.001 {
                            v.fill(0.8);
                        }
                    }
                }
                f.push(&x, due);
                n += block;
            }
        })
    }
    fn plan(seq: Id, track: Id, dir: &Path) -> Plan {
        Plan { seq, track, at: Time::SECOND * 2, until: Some(Time::SECOND * 4), preroll: 1.0, count: 2, beat: 0.4, device: String::new(), monitor: false, dir: dir.into(), name: "VO".into() }
    }
    /// Where the clicks of a take are on the timeline.
    fn clicks(e: &Engine, seq: Id, clip: Id) -> Vec<f64> {
        let p = e.project();
        let c = p.seq(seq).unwrap().clip(clip).unwrap().clone();
        let m = p.media_item(c.media).unwrap();
        let a = e.sound.assets.get_blocking(m);
        let (n, ch, rate) = (a.frames(), a.channels() as usize, a.sample_rate() as usize);
        let mut x = vec![0.0f32; n as usize * ch];
        a.wait_ready(n).unwrap();
        a.read(0, &mut x);
        let mut out = vec![];
        let mut i = 0;
        while i < n as usize {
            if x[i * ch] > 0.4 {
                out.push((c.start - c.src_in).secs() + i as f64 / rate as f64);
                i += rate / 2;
            }
            i += 1;
        }
        out
    }
    trait Blocking {
        fn get_blocking(&self, m: &MediaItem) -> Arc<dyn pn_media::AudioAsset>;
    }
    impl Blocking for pn_audio::MediaAssets {
        fn get_blocking(&self, m: &MediaItem) -> Arc<dyn pn_media::AudioAsset> {
            use pn_audio::Assets;
            for _ in 0..500 {
                if let Some(a) = self.get(m, 0, 48000) {
                    return a;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("{} does not open", m.path)
        }
    }
    #[test]
    fn a_take_lies_where_it_was_spoken() {
        let (e, f, seq, track) = rig(10);
        let dir = scratch("align");
        let stop = Arc::new(AtomicBool::new(false));
        let m = mic(&e, &f, &stop);
        let before = e.project();
        e.voice.start(plan(seq, track, &dir)).unwrap();
        assert!(e.voice.busy() && e.voice.start(plan(seq, track, &dir)).is_err());
        let t = e.voice.wait().unwrap().unwrap();
        assert_eq!((t.start, t.number, t.lost_frames, t.track), (Time::SECOND * 2, 1, 0, track));
        assert!((t.dur.secs() - 2.0).abs() < 0.05, "{:?}", t.dur);
        // the pre-roll is there as a handle
        assert!(t.file_start < Time::from_secs(1.9));
        // (before the first sample is heard the clock stands, the click of that second with it)
        let c: Vec<f64> = clicks(&e, seq, t.clip).into_iter().filter(|x| *x > 1.5).collect();
        assert!(c.len() >= 2, "{c:?}");
        for x in &c {
            assert!((x - x.round()).abs() < 0.001, "{c:?}");
        }
        // a second take replaces the clip; the first can be chosen again; one undo per take
        e.voice.start(plan(seq, track, &dir)).unwrap();
        let u = e.voice.wait().unwrap().unwrap();
        let p = e.project();
        assert_eq!((u.number, takes(&p, seq, track).len(), p.seq(seq).unwrap().track(track).unwrap().clips.len()), (2, 2, 1));
        e.doc.edit("Choose take", "", |p| choose(p, seq, u.clip, t.media)).unwrap();
        for x in clicks(&e, seq, u.clip).into_iter().filter(|x| *x > 1.5) {
            assert!((x - x.round()).abs() < 0.001);
        }
        e.doc.undo();
        e.doc.undo();
        e.doc.undo();
        assert_eq!(*e.project(), *before);
        stop.store(true, Release);
        m.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// aud-voiceover: what is seen and heard of a recording while it is made: the beeps fall where they are to fall before the punch in (the last one a beat
    /// before it), the numbers count down, the phases come one after the other, the meter shows the input, and who speaks hears himself only when asked for
    /// and only while it records. Within 5 ms.
    #[test]
    fn a_recording_counts_down_and_shows_and_lets_hear_its_input() {
        let (e, f, seq, track) = rig(10);
        let dir = scratch("count");
        let stop = Arc::new(AtomicBool::new(false));
        let m = mic(&e, &f, &stop);
        let gain = || e.sound.opened().map_or(0.0, |p| p.listen().input());
        assert_eq!(gain(), 0.0);
        // (preroll, count, beat): the pre-roll longer than the count, the count longer than the pre-roll, no count
        for (preroll, count, beat, monitor) in [(1.5, 2, 0.4, true), (0.2, 3, 0.4, false), (0.6, 0, 1.0, false)] {
            let at = Time::SECOND * 3;
            e.voice.start(Plan { at, until: Some(at + Time::SECOND), preroll, count, beat, monitor, ..plan(seq, track, &dir) }).unwrap();
            let (mut seen, mut beeps, mut peak, mut heard): (Vec<Status>, Vec<f64>, f32, bool) = (vec![], vec![], 0.0, false);
            while e.voice.busy() {
                let s = e.voice.status();
                if let Some(p) = e.sound.opened() {
                    let b = p.listen().beeps();
                    // (from when the timeline's clock is known)
                    let (t, host) = p.clock();
                    if p.is_playing() && t > at - Time::SECOND / 2 && t < at && !b.is_empty() {
                        beeps = b.iter().map(|h| t.secs() + (*h as f64 - host as f64) * 1e-9).collect();
                    }
                    if s.phase == Phase::Recording || s.phase == Phase::PreRoll {
                        heard |= p.listen().input() > 0.0;
                    }
                }
                peak = peak.max(s.input.as_ref().map_or(0.0, |i| i.peak[0]));
                assert_eq!(s.monitoring, monitor, "{s:?}");
                seen.push(s);
                std::thread::sleep(Duration::from_millis(3));
            }
            e.voice.wait().unwrap().unwrap();
            let what = format!("{preroll} {count} {beat}");
            // the beeps
            assert_eq!(beeps.len(), count as usize, "{what}: {beeps:?}");
            for (k, b) in beeps.iter().enumerate() {
                let want = at.secs() - (count as usize - k) as f64 * beat;
                assert!((b - want).abs() <= 0.005, "{what}: beep {k} at {b:.4}, not {want:.4}");
            }
            // the numbers
            let run: Vec<&Status> = seen.iter().filter(|s| s.phase != Phase::Finishing && s.phase != Phase::Idle).collect();
            assert!(run.windows(2).all(|w| w[1].beats_left <= w[0].beats_left), "{what}");
            let mut left: Vec<u32> = run.iter().map(|s| s.beats_left).collect();
            left.dedup();
            assert_eq!(left, (0..=count).rev().collect::<Vec<_>>(), "{what}");
            for s in run.iter().filter(|s| s.input.is_some()) {
                // as many as there are beeps between now and the punch in
                let to_come = (s.to_go / beat).max(0.0).min(count as f64);
                assert!((s.beats_left as f64 - to_come - 0.5).abs() <= 0.51, "{what}: {} left, {:.2} s to go", s.beats_left, s.to_go);
            }
            let on: Vec<&&Status> = run.iter().filter(|s| s.phase == Phase::PreRoll).collect();
            assert!(on.iter().all(|s| s.to_go > -0.02) && run.iter().filter(|s| s.phase == Phase::Recording).all(|s| s.to_go <= 0.0), "{what}");
            let mut phases: Vec<Phase> = run.iter().map(|s| s.phase).collect();
            phases.dedup();
            assert!(phases.ends_with(&[Phase::PreRoll, Phase::Recording]) && phases.len() <= 3, "{what}: {phases:?}");
            // the meter saw the clicks (0.8) that the microphone heard, and the file grew
            assert!(peak > 0.7, "{what}: {peak}");
            assert!(run.last().unwrap().input.as_ref().unwrap().recorded > 0.9, "{what}");
            // the ear
            assert_eq!((heard, gain()), (monitor, 0.0), "{what}");
        }
        stop.store(true, Release);
        m.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// The place is right to 5 ms (here to 1) of inputs of other rates and channels.
    #[test]
    fn inputs_of_every_rate_lie_where_they_were_spoken() {
        for (ch, rate) in [(2, 44100.0), (1, 96000.0), (1, 16000.0)] {
            let (e, _, seq, track) = rig(10);
            let f = Fake::new(ch, rate);
            e.voice.set_fake(Some(f.clone()));
            let dir = scratch(&format!("rate-{rate}"));
            let stop = Arc::new(AtomicBool::new(false));
            let m = mic(&e, &f, &stop);
            e.voice.start(plan(seq, track, &dir)).unwrap();
            let t = e.voice.wait().unwrap().unwrap();
            let c: Vec<f64> = clicks(&e, seq, t.clip).into_iter().filter(|x| *x > 1.5).collect();
            assert!(c.len() >= 2 && c.iter().all(|x| (x - x.round()).abs() < 0.0015), "{ch} x {rate}: {c:?}");
            stop.store(true, Release);
            m.join().unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
    /// An input that goes away in the middle: what was spoken until then is a take on the timeline, and the error says so.
    #[test]
    fn an_input_that_goes_away_leaves_what_was_spoken() {
        let (e, f, seq, track) = rig(30);
        let dir = scratch("away");
        let stop = Arc::new(AtomicBool::new(false));
        let m = mic(&e, &f, &stop);
        e.voice.start(Plan { at: Time::SECOND, until: None, preroll: 0.0, count: 0, ..plan(seq, track, &dir) }).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        stop.store(true, Release);
        m.join().unwrap();
        let err = format!("{:#}", e.voice.wait().unwrap_err());
        assert!(err.contains("is kept"), "{err}");
        let t = e.voice.status().last.expect("a take");
        let c = e.project().seq(seq).unwrap().clip(t.clip).cloned().expect("on the timeline");
        assert!(c.start == Time::SECOND && (0.5..=1.8).contains(&c.dur.secs()) && std::path::Path::new(&t.path).exists(), "{t:?}");
        // and the next one begins as if nothing had been
        assert!(!e.voice.busy());
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn recording_can_be_stopped_cancelled_and_does_not_touch_other_clips() {
        let (e, f, seq, track) = rig(10);
        let dir = scratch("stop");
        let stop = Arc::new(AtomicBool::new(false));
        let m = mic(&e, &f, &stop);
        let open = Plan { until: None, preroll: 0.3, count: 0, at: Time::SECOND, ..plan(seq, track, &dir) };
        e.voice.start(open.clone()).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(e.voice.status().phase, Phase::Recording);
        e.voice.cancel().unwrap();
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none() && e.project().media.is_empty() && !f.open());
        e.voice.start(open.clone()).unwrap();
        std::thread::sleep(Duration::from_millis(1600));
        let t = e.voice.stop().unwrap().unwrap();
        assert!(t.start == Time::SECOND && t.dur > Time::SECOND / 3, "{t:?}");
        // a clip that is no take is not overwritten: the next recording gets a track of its own
        e.doc
            .edit("x", "", |p| {
                p.clip_mut(seq, t.clip)?.media = 0;
                p.clip_mut(seq, t.clip)?.kind = ClipKind::Generator;
                Ok(())
            })
            .unwrap();
        e.voice.start(open).unwrap();
        std::thread::sleep(Duration::from_millis(1600));
        let u = e.voice.stop().unwrap().unwrap();
        assert!(u.track != track && e.project().seq(seq).unwrap().audio.len() == 2);
        // a locked track says so
        e.doc.edit("lock", "", |p| { p.track_mut(seq, track)?.locked = true; Ok(()) }).unwrap();
        assert!(format!("{:#}", e.voice.start(plan(seq, track, &dir)).unwrap_err()).contains("locked"));
        stop.store(true, Release);
        m.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn an_empty_timeline_records_too_and_a_silent_device_is_noticed() {
        let (e, f, seq, track) = rig(0);
        let dir = scratch("empty");
        let stop = Arc::new(AtomicBool::new(false));
        let m = mic(&e, &f, &stop);
        e.voice.start(Plan { at: Time::ZERO, until: Some(Time::SECOND), preroll: 0.0, count: 0, ..plan(seq, track, &dir) }).unwrap();
        let t = e.voice.wait().unwrap().unwrap();
        assert!(t.start <= Time::SECOND / 5 && (t.dur.secs() - 0.9).abs() < 0.25, "{t:?}");
        stop.store(true, Release);
        m.join().unwrap();
        e.voice.start(Plan { at: Time::ZERO, until: None, preroll: 0.0, count: 0, ..plan(seq, track, &dir) }).unwrap();
        let err = e.voice.wait().unwrap_err();
        assert!(format!("{err:#}").contains("stopped delivering") || format!("{err:#}").contains("nothing was recorded"), "{err:#}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn the_prompter_follows_the_script_or_the_subtitles() {
        let mut s = Sequence { rate: FrameRate::new(25, 1), script: "[00:00:01:00] Hello\n\n[00:00:03:12] and\nunderneath".into(), ..Default::default() };
        let l = script(&s);
        assert_eq!(l.len(), 3);
        assert!(l[0].at == Some(Time::SECOND) && l[1].at == Some(s.rate.from_frame(87)) && l[2].at.is_none() && l[2].text == "underneath");
        assert_eq!((current(&l, Time::ZERO), current(&l, Time::SECOND * 2), current(&l, Time::SECOND * 9)), (None, Some(0), Some(1)));
        s.script.clear();
        let mut c = Clip { id: 7, kind: ClipKind::Title, start: Time::SECOND, dur: Time::SECOND, ..Default::default() };
        c.gen_params.set_text("text", "sub");
        s.subs.push(Arc::new(Track { id: 8, kind: TrackKind::Subtitle, clips: vec![Arc::new(c)], ..Default::default() }));
        assert_eq!(script(&s), vec![Line { at: Some(Time::SECOND), text: "sub".into() }]);
    }
}
