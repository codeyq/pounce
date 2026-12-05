//! The sampler of foley (aud-adr): keys of a MIDI device play sounds of the media pool at once, as loud as they are struck; while the timeline plays,
//! what is played is laid on a track where it was heard, one undo step a pass. A sound of a choke group ends the one of its group that still sounds where
//! it begins, in what is heard and in what is laid. A sound says in its metadata which key plays it and its group, so pads are kept, undone and copied
//! with the project.
use crate::playback::Playback;
use crate::sound::Sound;
use parking_lot::Mutex;
use pn_base::*;
use pn_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Duration;

/// Metadata of a sound that a key plays: the key (0 to 127), its choke group (1 to 16).
pub const NOTE: &str = "sampler.note";
pub const GROUP: &str = "sampler.group";
/// What a key plays of a sound at most.
pub const LONGEST: f64 = 10.0;
/// A sound that the next one of its group ends fades out in this long (`pn_audio::pads::CHOKE`).
pub const CHOKE: f64 = pn_audio::pads::CHOKE;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Pad {
    pub media: Id,
    pub note: u8,
    /// 0: none.
    pub group: u8,
    pub name: String,
    /// What it plays.
    pub len: Time,
}
fn len_of(m: &MediaItem) -> Time {
    m.info.audio.first().map_or(m.info.duration, |a| a.duration).min(Time::from_secs(LONGEST))
}
/// The pads of a project, by key.
pub fn pads(p: &Project) -> Vec<Pad> {
    let num = |m: &MediaItem, k: &str| m.info.meta.get(k).and_then(|v| v.parse::<u8>().ok());
    let mut v: Vec<Pad> = p
        .media
        .values()
        .filter_map(|m| Some(Pad { media: m.id, note: num(m, NOTE).filter(|n| *n < 128)?, group: num(m, GROUP).filter(|g| *g <= 16).unwrap_or(0), name: m.name.clone(), len: len_of(m) }))
        .collect();
    v.sort_by_key(|x| (x.note, x.media));
    v
}
/// A sound gets a key (None: it has none any more) and a group; a key plays one sound, and another one that it played loses it.
pub fn set_pad(p: &mut Project, media: Id, note: Option<u8>, group: u8) -> Result<()> {
    let m = p.media_item(media).with_context(|| format!("there is no media:{media}; media_get lists them"))?;
    ensure!(!m.info.audio.is_empty(), "media:{media} '{}' has no sound", m.name);
    ensure!(note.is_none_or(|n| n < 128), "note: 0 to 127");
    ensure!(group <= 16, "group: 0 (none) to 16");
    let others: Vec<Id> = pads(p).iter().filter(|x| note == Some(x.note) && x.media != media).map(|x| x.media).collect();
    for o in others {
        if let Some(m) = p.media.get_mut(&o) {
            let m = Arc::make_mut(m);
            m.info.meta.remove(NOTE);
            m.info.meta.remove(GROUP);
        }
    }
    let m = Arc::make_mut(p.media.get_mut(&media).context("media")?);
    match note {
        Some(n) => {
            m.info.meta.insert(NOTE.into(), n.to_string());
            if group > 0 { m.info.meta.insert(GROUP.into(), group.to_string()) } else { m.info.meta.remove(GROUP) };
        }
        None => {
            m.info.meta.remove(NOTE);
            m.info.meta.remove(GROUP);
        }
    }
    Ok(())
}
/// A key that was struck.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Hit {
    pub note: u8,
    pub velocity: u8,
    pub media: Id,
    pub group: u8,
    /// Where on the timeline it was heard.
    pub at: Time,
    pub len: Time,
}
/// The gain of a velocity: 127 plays the sound as it is, 64 at half its amplitude.
pub fn gain(velocity: u8) -> f32 {
    velocity.min(127) as f32 / 127.0
}
/// The same in dB, as the volume of a clip.
pub fn volume(velocity: u8) -> f32 {
    20.0 * gain(velocity.max(1)).log10()
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    pub on: bool,
    /// The MIDI device whose keys play ("": any).
    pub device: String,
    pub seq: Id,
    pub track: Id,
    /// Keys struck that had a sound, and how many of them were heard.
    pub played: u64,
    pub heard: u64,
    /// Keys without a sound.
    pub silent: u64,
    /// Hits of the pass that goes on.
    pub pass: usize,
    /// Clips that the last pass laid.
    pub laid: Vec<Id>,
    pub error: String,
}
/// Sounds by key, as they are heard (stereo at the rate of the player).
type Sounds = BTreeMap<u8, (Pad, Option<pn_audio::pads::Sound>)>;
#[derive(Default)]
struct Inner {
    status: Status,
    opened: u64,
    sounds: Sounds,
    pass: Vec<Hit>,
    /// Running status of the device.
    running: u8,
}
pub struct Foley {
    doc: Arc<Document>,
    sound: Arc<Sound>,
    playback: Arc<Playback>,
    sh: Arc<Mutex<Inner>>,
    on: Arc<AtomicBool>,
    watch: Mutex<Option<std::thread::JoinHandle<()>>>,
}
impl Foley {
    pub fn new(doc: Arc<Document>, sound: Arc<Sound>, playback: Arc<Playback>) -> Foley {
        Foley { doc, sound, playback, sh: Arc::default(), on: Arc::default(), watch: Mutex::new(None) }
    }
    pub fn is_on(&self) -> bool {
        self.on.load(Acquire)
    }
    pub fn status(&self) -> Status {
        let mut s = self.sh.lock().status.clone();
        s.pass = self.sh.lock().pass.len();
        s.heard = self.sound.player().map_or(0, |p| p.listen().pads.heard());
        s
    }
    /// Keys of `device` ("": any) play the pads of the project; what is played while `seq` plays is laid on `track`.
    pub fn start(&self, seq: Id, track: Id, device: &str) -> Result<()> {
        let (opened, p) = self.doc.here();
        let s = p.seq(seq).context("no such timeline")?;
        let t = s.audio.iter().find(|t| t.id == track).with_context(|| format!("{} is no audio track", s.track_label(track)))?;
        ensure!(!t.locked, "track {} is locked", s.track_label(track));
        ensure!(t.feed.layer_of == 0, "{} is a layer, which is not heard: the sampler lays on a track", s.track_label(track));
        let all = pads(&p);
        ensure!(!all.is_empty(), "no sound has a key: audio_record op=pad(media, note) gives one");
        // (what the last one could not lay was said then)
        let _ = self.stop();
        let sounds = heard(&self.sound, &p, all, &BTreeMap::new());
        *self.sh.lock() = Inner { status: Status { on: true, device: device.into(), seq, track, ..Status::default() }, opened, sounds, pass: vec![], running: 0 };
        self.on.store(true, Release);
        // a pass ends where the timeline stops; keys that are given or taken meanwhile play at once
        let (sh, on, pb, doc, sound) = (self.sh.clone(), self.on.clone(), self.playback.clone(), self.doc.clone(), self.sound.clone());
        let t = std::thread::Builder::new().name("foley".into()).spawn(move || {
            let mut seen = doc.revision();
            while on.load(Acquire) {
                std::thread::sleep(Duration::from_millis(20));
                if !pb.is_playing() {
                    lay_pass(&sh, &doc);
                }
                if doc.revision() != seen {
                    seen = doc.revision();
                    let p = doc.snapshot();
                    let was = sh.lock().sounds.clone();
                    let now = heard(&sound, &p, pads(&p), &was);
                    sh.lock().sounds = now;
                }
            }
        })?;
        *self.watch.lock() = Some(t);
        Ok(())
    }
    /// Keys play nothing any more; what was played in the pass that goes on is laid.
    pub fn stop(&self) -> Result<Vec<Id>> {
        self.on.store(false, Release);
        if let Some(t) = self.watch.lock().take() {
            let _ = t.join();
        }
        let laid = lay_pass(&self.sh, &self.doc);
        let mut i = self.sh.lock();
        i.status.on = false;
        i.sounds.clear();
        ensure!(i.status.error.is_empty(), "{}", i.status.error);
        Ok(laid)
    }
    /// A packet of a MIDI device that came at host time `host` (ns). True when it was keys of the sampler and nothing else.
    pub fn bytes(&self, device: &str, b: &[u8], host: u64) -> bool {
        if !self.on.load(Acquire) {
            return false;
        }
        let mut keys = vec![];
        let only = {
            let mut i = self.sh.lock();
            if !i.status.device.is_empty() && i.status.device != device {
                return false;
            }
            notes(&mut i.running, b, &mut keys)
        };
        for (k, v) in keys {
            self.strike(k, v, host);
        }
        only
    }
    /// A key is struck with `velocity` (1 to 127) at host time `host`: its sound is heard at once, and laid where the timeline was heard then while it plays.
    pub fn strike(&self, note: u8, velocity: u8, host: u64) -> Option<Hit> {
        let (playing, at) = (self.playback.is_playing(), self.playback.position());
        let mut i = self.sh.lock();
        let Some((pad, heard)) = i.sounds.get(&note).cloned() else {
            i.status.silent += 1;
            return None;
        };
        i.status.played += 1;
        if let (Some(s), Some(pl)) = (heard, self.sound.player()) {
            pl.listen().pads.hit(pn_audio::pads::Hit { sound: s, gain: gain(velocity), group: pad.group, at: host });
        }
        let hit = Hit { note, velocity, media: pad.media, group: pad.group, at, len: pad.len };
        if playing && self.playback.sequence().is_some_and(|q| q.id == i.status.seq) {
            i.pass.push(hit.clone());
        }
        Some(hit)
    }
}
impl Drop for Foley {
    fn drop(&mut self) {
        self.on.store(false, Release);
        if let Some(t) = self.watch.get_mut().take() {
            let _ = t.join();
        }
    }
}
/// Keys that go down in MIDI bytes (MIDI 1.0 Detailed Specification, Note On 9n with a velocity above 0; running status); true when they are all there is
/// besides keys that go up and real time.
fn notes(running: &mut u8, b: &[u8], out: &mut Vec<(u8, u8)>) -> bool {
    let (mut i, mut only) = (0, true);
    while i < b.len() {
        let x = b[i];
        if x >= 0xF8 {
            i += 1;
            continue;
        }
        if x >= 0x80 {
            *running = if x < 0xF0 { x } else { 0 };
            i += 1;
            if x >= 0xF0 {
                only = false;
                // the rest of a message of the system is no key
                while i < b.len() && b[i] < 0x80 {
                    i += 1
                }
            }
            continue;
        }
        let kind = *running & 0xF0;
        let need = match kind {
            0xC0 | 0xD0 => 1,
            0 => {
                i += 1;
                only = false;
                continue;
            }
            _ => 2,
        };
        if i + need > b.len() {
            return false;
        }
        match kind {
            0x90 if b[i + 1] > 0 => out.push((b[i], b[i + 1])),
            0x90 | 0x80 => {}
            _ => only = false,
        }
        i += need;
    }
    only && !b.is_empty()
}
/// The sounds of the pads as they are heard: interleaved stereo at the rate of the output (none without one). What was made for the same pad is kept.
fn heard(sound: &Sound, p: &ProjectRef, all: Vec<Pad>, was: &Sounds) -> Sounds {
    let rate = sound.player().map(|pl| pl.rate());
    let mut out = BTreeMap::new();
    for x in all {
        let made = match was.get(&x.note) {
            Some((y, h)) if y.media == x.media && y.len == x.len && h.is_some() => h.clone(),
            _ => rate.and_then(|r| heard_as(sound, p, &x, r).map_err(|e| logw!("audio", "the sound of key {}: {e:#}", x.note)).ok()),
        };
        out.insert(x.note, (x, made));
    }
    out
}
/// The sound of a pad as it is heard: interleaved stereo at `rate`.
fn heard_as(sound: &Sound, p: &ProjectRef, x: &Pad, rate: u32) -> Result<pn_audio::pads::Sound> {
    let mut q = (**p).clone();
    let clip = Clip { id: q.new_id(), kind: ClipKind::Media, media: x.media, dur: x.len, name: x.name.clone(), ..Default::default() };
    let track = Track { id: q.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(clip)], ..Default::default() };
    let s = Sequence { id: q.new_id(), rate: FrameRate::new(25, 1), audio: vec![Arc::new(track)], ..Default::default() };
    let n = x.len.to_scale(rate as i64);
    let (q, s) = (Arc::new(q), Arc::new(s));
    let v = pn_audio::offline::render_range(&q, &s, rate, (0, n), &*sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true)?;
    Ok(v.into())
}
/// The pass that went on is laid, if there is one: one step.
fn lay_pass(sh: &Mutex<Inner>, doc: &Arc<Document>) -> Vec<Id> {
    let (hits, seq, track, opened) = {
        let mut i = sh.lock();
        if i.pass.is_empty() {
            return vec![];
        }
        (std::mem::take(&mut i.pass), i.status.seq, i.status.track, i.opened)
    };
    let r = doc.edit_in(Some(opened), None, "Foley", "", |p| lay(p, seq, track, &hits));
    let mut i = sh.lock();
    match r {
        Ok((laid, _)) => {
            i.status.laid = laid.clone();
            i.status.error.clear();
            laid
        }
        Err(e) => {
            logw!("audio", "foley: {e:#}");
            i.status.error = format!("{e:#}");
            vec![]
        }
    }
}
/// Hits become clips where they were heard, to the sample: on `track`, and where it has something there already or another hit still sounds, on tracks
/// under it (made for it when there are none). A hit of a choke group ends where the next one of its group begins, with a fade of 5 ms.
pub fn lay(p: &mut Project, seq: Id, track: Id, hits: &[Hit]) -> Result<Vec<Id>> {
    let mut hits = hits.to_vec();
    hits.sort_by_key(|h| h.at);
    let s = p.seq(seq).cloned().context("the timeline is gone")?;
    let name = s.audio.iter().find(|t| t.id == track).map(|t| if t.name.is_empty() { s.track_label(track) } else { t.name.clone() }).context("the track is gone")?;
    let choke = Time::from_secs(CHOKE);
    let ends: Vec<(Time, bool)> = hits
        .iter()
        .enumerate()
        .map(|(k, h)| {
            let end = h.at + h.len;
            match hits[k + 1..].iter().find(|x| h.group > 0 && x.group == h.group).filter(|x| x.at < end) {
                Some(x) => (x.at.max(h.at + Time(1)), true),
                None => (end, false),
            }
        })
        .collect();
    let mut lanes = vec![track];
    let mut made = vec![];
    for (h, (end, cut)) in hits.iter().zip(ends) {
        let free = |p: &Project, t: Id| p.seq(seq).and_then(|s| s.track(t)).is_some_and(|t| !t.locked && t.clips.iter().all(|c| c.end() <= h.at || c.start >= end));
        let lane = match lanes.iter().copied().find(|t| free(p, *t)) {
            Some(t) => t,
            None => {
                let s = p.seq(seq).context("timeline")?;
                let last = *lanes.last().unwrap_or(&track);
                let at = s.audio.iter().position(|t| t.id == last).map(|k| k + 1);
                let t = pn_model::edit::add_track(p, seq, TrackKind::Audio, at, &format!("{name} {}", lanes.len() + 1))?;
                lanes.push(t);
                t
            }
        };
        let media = p.media_item(h.media).with_context(|| format!("media:{} is gone", h.media))?.name.clone();
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Media, media: h.media, name: media, start: h.at, dur: end - h.at, ..Default::default() };
        c.audio.set_f(schemas::clip_audio(), "volume", volume(h.velocity))?;
        if cut {
            c.fade_out = choke.min(c.dur);
        }
        let id = c.id;
        let t = p.track_mut(seq, lane)?;
        t.clips.push(Arc::new(c));
        t.clips.sort_by_key(|c| c.start);
        made.push(id);
    }
    Ok(made)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_are_read_from_midi_bytes() {
        let mut r = 0;
        let mut out = vec![];
        // running status, a key that goes up, real time between
        assert!(notes(&mut r, &[0x90, 36, 100, 38, 0, 0xF8, 40, 127, 0x80, 36, 0], &mut out));
        assert_eq!(out, [(36, 100), (40, 127)]);
        out.clear();
        assert!(!notes(&mut r, &[0x99, 42, 90, 0xB0, 7, 100], &mut out), "a control is something else");
        assert_eq!(out, [(42, 90)]);
        out.clear();
        assert!(!notes(&mut r, &[0xF1, 0x23], &mut out) && out.is_empty());
    }
    #[test]
    fn velocity_is_amplitude() {
        assert_eq!(gain(127), 1.0);
        assert!((volume(64) - 20.0 * (64.0f32 / 127.0).log10()).abs() < 1e-6 && (volume(64) + 5.95).abs() < 0.01);
    }
}
