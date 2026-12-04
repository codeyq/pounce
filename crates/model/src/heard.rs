//! What is heard, for parameters that follow it: how loud a recording is over time and where its beats are (`Heard`, kept with the media item, so that a project says
//! the same picture everywhere), and what that makes of a clip, a track or a timeline at a moment, with their volumes and fades. Effects, pan and buses are not counted.
use crate::expr::{Ask, HEARD, Hit, Told};
use crate::model::*;
use crate::schemas;
use pn_base::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// Levels a second.
pub const RATE: i64 = 50;
/// As long as is kept: a day.
const MOST: usize = RATE as usize * 86_400;
const FLOOR: f64 = -90.0;
/// What an audio stream of a media item is like over time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heard {
    #[serde(skip_serializing_if = "crate::model::dflt")]
    pub stream: u32,
    /// Of the recording it was measured of (`MediaInfo::fingerprint`), 0 = not known.
    #[serde(skip_serializing_if = "crate::model::dflt")]
    pub fingerprint: u64,
    /// The level (RMS, full scale 1) of every fiftieth of a second: 0 silence, else -90 dB + (n - 1) · 90/254 dB.
    #[serde(serialize_with = "to_text", deserialize_with = "of_text")]
    pub levels: Vec<u8>,
    /// Beats: when (media time), and their place in the bar from 0.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beats: Vec<(Time, u8)>,
}
fn to_text<S: Serializer>(v: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(&base64_encode(v))
}
fn of_text<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
    let t = String::deserialize(d)?;
    if t.len() > MOST * 2 {
        return Err(serde::de::Error::custom("levels of more than a day"));
    }
    base64_decode(&t).map_err(serde::de::Error::custom)
}
fn code(rms: f64) -> u8 {
    let db = 20.0 * rms.max(1e-12).log10();
    if db <= FLOOR { 0 } else { (1.0 + (db.min(0.0) - FLOOR) / -FLOOR * 254.0).round() as u8 }
}
fn loud(code: u8) -> f64 {
    if code == 0 { 0.0 } else { 10f64.powf((FLOOR - (code - 1) as f64 * FLOOR / 254.0) / 20.0) }
}
impl Heard {
    /// Of the channels of a recording, each as loud as the others (the mean of their power).
    pub fn of(channels: &[&[f32]], rate: u32) -> Heard {
        let n = channels.iter().map(|c| c.len()).max().unwrap_or(0);
        let long = (n as u64 * RATE as u64).div_ceil(rate.max(1) as u64).min(MOST as u64) as i64;
        let at = |i: i64| (i * rate as i64 / RATE) as usize;
        let level = |i: i64| {
            let (a, b) = (at(i), at(i + 1));
            let part = |c: &&[f32]| c.get(a..b.min(c.len())).unwrap_or(&[]).iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
            let all: f64 = channels.iter().map(part).sum();
            code((all / (channels.len().max(1) * (b - a).max(1)) as f64).sqrt())
        };
        Heard { levels: (0..long).map(level).collect(), ..Default::default() }
    }
    /// 0..1 at a moment of the recording: between the middles of two fiftieths.
    pub fn level(&self, t: Time) -> f64 {
        let x = t.secs() * RATE as f64 - 0.5;
        let i = x.floor();
        let of = |i: f64| if i < 0.0 || t.0 < 0 { 0.0 } else { self.levels.get(i as usize).map_or(0.0, |c| loud(*c)) };
        // (before the middle of the first and behind that of the last it is as there)
        let first = of(i.max(0.0));
        let next = of((i + 1.0).min((self.levels.len() as f64 - 1.0).max(0.0)));
        if t.secs() * RATE as f64 >= self.levels.len() as f64 { 0.0 } else { first + (next - first) * (x - i) }
    }
    /// The last beat (every so many, counted from `offset` beats behind the first of a bar) up to a moment.
    pub fn beat(&self, t: Time, every: i64, offset: i64) -> Option<(usize, Time)> {
        let first = self.beats.iter().position(|b| b.1 == 0).unwrap_or(0) as i64 + offset;
        let i = self.beats.partition_point(|b| b.0 <= t) as i64 - 1;
        let i = i - (i - first).rem_euclid(every.max(1));
        (i >= 0).then(|| (i as usize, self.beats[i as usize].0))
    }
    /// Of a part of the recording, which is a recording of its own (to a fiftieth of a second).
    pub fn part(&mut self, from: Time, to: Time) {
        let at = |t: Time| ((t.secs() * RATE as f64).round().max(0.0) as usize).min(self.levels.len());
        self.levels = self.levels[at(from)..at(to).max(at(from))].to_vec();
        self.beats.retain(|b| b.0 >= from && b.0 < to);
        self.beats.iter_mut().for_each(|b| b.0 -= from);
        self.fingerprint = 0;
    }
    fn sound(&self) -> bool {
        self.levels.len() <= MOST && self.beats.len() <= 1 << 20 && self.beats.iter().all(|b| b.0.0 >= 0) && self.beats.windows(2).all(|w| w[0].0 < w[1].0)
    }
}
impl MediaItem {
    /// What was measured of an audio stream of the recording that lies there.
    pub fn loudness_of(&self, stream: u32) -> Option<&Arc<Heard>> {
        self.measured.iter().find(|h| h.stream == stream && (h.fingerprint == 0 || self.info.fingerprint == 0 || h.fingerprint == self.info.fingerprint))
    }
}
pub(crate) fn wrong(m: &MediaItem) -> Option<&'static str> {
    let twice = m.measured.iter().enumerate().any(|(i, h)| m.measured[..i].iter().any(|o| o.stream == h.stream));
    if twice {
        return Some("a stream that was measured twice");
    }
    m.measured.iter().any(|h| !h.sound()).then_some("beats that do not follow each other")
}
pub(crate) fn mend(m: &mut MediaItem) {
    let mut seen = std::collections::HashSet::new();
    m.measured.retain(|h| h.sound() && seen.insert(h.stream));
}

/// How a fade of sound rises over its length (0..1), by its curve (`schemas::AFADE`).
pub fn fade(curve: i32, x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    match curve {
        0 => x,
        2 => 0.5 - 0.5 * (x * std::f64::consts::PI).cos(),
        3 => (1000f64.powf(x) - 1.0) / 999.0,
        4 => (1.0 + 9.0 * x).log10(),
        _ => (x * std::f64::consts::FRAC_PI_2).sin(),
    }
}
/// Timelines in each other.
const DEEP: u32 = 8;
type Rs<T> = std::result::Result<T, String>;
fn gain(db: f32) -> f64 {
    if db <= -100.0 { 0.0 } else { 10f64.powf(db as f64 / 20.0) }
}
/// Its own gain at a moment of the timeline: volume and fades.
fn own(c: &Clip, t: Time) -> f64 {
    let s = schemas::clip_audio();
    let lt = c.local_time(t);
    let mut g = gain(c.audio.float(s, "volume", lt));
    let curve = |id: &str| c.audio.float(s, id, lt).round() as i32;
    if c.fade_in.0 > 0 {
        let (from, long) = c.fade_in_run();
        g *= fade(curve("fade_in_curve"), (t - from).0 as f64 / long.0.max(1) as f64)
    }
    if c.fade_out.0 > 0 {
        let (to, long) = c.fade_out_run();
        g *= fade(curve("fade_out_curve"), (to - t).0 as f64 / long.0.max(1) as f64)
    }
    g
}
/// Media whose sound a moment needs and nobody has measured.
pub fn unmeasured(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.info.has_audio() && m.loudness_of(c.stream).is_none())
}
fn there(c: &Clip, t: Time) -> bool {
    c.enabled && c.start <= t && t < c.end()
}
/// The power of what is heard of a clip.
fn clip(p: &Project, c: &Clip, t: Time, deep: u32) -> Rs<f64> {
    if !there(c, t) || c.freeze {
        return Ok(0.0);
    }
    let at = c.source_time(t);
    let x = match c.kind {
        ClipKind::Media => {
            let Some(m) = p.media.get(&c.media).filter(|m| m.info.has_audio()) else { return Ok(0.0) };
            let h = m.loudness_of(c.stream).ok_or_else(|| format!("the sound of {} is not measured yet", m.name))?;
            h.level(at).powi(2)
        }
        _ if c.is_nested() && deep < DEEP => p.seq(c.sequence).map_or(Ok(0.0), |s| timeline(p, s, at, deep + 1))?,
        _ => 0.0,
    };
    Ok(x * own(c, t).powi(2))
}
fn track(p: &Project, tr: &Track, t: Time, deep: u32) -> Rs<f64> {
    let Some((_, c)) = tr.at(t).filter(|_| !tr.muted) else { return Ok(0.0) };
    Ok(clip(p, c, t, deep)? * gain(tr.audio.float(schemas::track_audio(), "volume", t)).powi(2))
}
fn timeline(p: &Project, s: &Sequence, t: Time, deep: u32) -> Rs<f64> {
    if s.master_muted {
        return Ok(0.0);
    }
    let mut sum = 0.0;
    for tr in &s.audio {
        sum += track(p, tr, t, deep)?
    }
    Ok(sum * gain(s.master.float(schemas::track_audio(), "volume", t)).powi(2))
}
/// What is listened to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Clip(Id),
    Track(Id),
    Timeline,
}
/// A cut through a sound that goes on as if there was none.
fn goes_on(a: &Clip, b: &Clip) -> bool {
    let same = a.kind == b.kind && a.media == b.media && a.stream == b.stream && a.sequence == b.sequence && a.reverse == b.reverse && !a.freeze && !b.freeze;
    same && a.end() == b.start && (a.source_time(a.end()) - b.source_time(b.start)).abs() <= Time(32)
}
/// What a clip is a part of: it, and what goes on before and behind it.
fn whole(t: &Track, i: usize) -> &[ClipRef] {
    let on = |i: usize| goes_on(&t.clips[i], &t.clips[i + 1]);
    let from = (0..i).rev().take_while(|k| on(*k)).last().unwrap_or(i);
    let to = (i..t.clips.len() - 1).take_while(|k| on(*k)).last().map_or(i, |k| k + 1);
    &t.clips[from..=to]
}
/// The clip itself where it is sound, else the sound that belongs to it; a cut through it changes nothing of what is heard of it.
fn sounding<'a>(s: &'a Sequence, id: Id) -> Rs<Vec<(&'a Track, &'a ClipRef)>> {
    let is = |is: &dyn Fn(&ClipRef) -> bool| -> Vec<(&'a Track, &'a ClipRef)> {
        let mut v: Vec<(&'a Track, &'a ClipRef)> = vec![];
        for t in &s.audio {
            for (i, _) in t.clips.iter().enumerate().filter(|x| is(x.1)) {
                for c in whole(t, i) {
                    if !v.iter().any(|x| x.1.id == c.id) {
                        v.push((t, c))
                    }
                }
            }
        }
        v
    };
    let v = is(&|c| c.id == id);
    if !v.is_empty() {
        return Ok(v);
    }
    let c = s.clip(id).ok_or_else(|| format!("clip:{id} is not there (any more)"))?;
    let v = is(&|x| c.link != 0 && x.link == c.link);
    if v.is_empty() { Err(format!("{} has no sound", if c.name.is_empty() { format!("clip:{id}") } else { c.name.clone() })) } else { Ok(v) }
}
/// Where the recording begins that a clip is a part of.
fn begins(s: &Sequence, c: &Clip) -> Time {
    let first = s.audio.iter().find_map(|t| t.clips.iter().position(|x| x.id == c.id).map(|i| &whole(t, i)[0]));
    first.map_or_else(|| c.source_time(c.start), |f| f.source_time(f.start))
}
/// Clips that are heard of a source, at a moment or (None) ever.
pub fn clips<'a>(s: &'a Sequence, of: Source, t: Option<Time>) -> Rs<Vec<&'a ClipRef>> {
    let at = |c: &&ClipRef| t.is_none_or(|t| there(c, t));
    Ok(match of {
        Source::Clip(id) => sounding(s, id)?.into_iter().map(|x| x.1).filter(at).collect(),
        Source::Track(id) => {
            let tr = s.audio.iter().find(|t| t.id == id).ok_or_else(|| format!("track:{id} is no sound track of this timeline"))?;
            match t {
                Some(t) => tr.at(t).map(|x| x.1).into_iter().collect(),
                None => tr.clips.iter().collect(),
            }
        }
        Source::Timeline => match t {
            Some(t) => s.audio.iter().filter(|x| !x.muted).filter_map(|x| x.at(t).map(|x| x.1)).collect(),
            None => s.audio.iter().flat_map(|t| &t.clips).collect(),
        },
    })
}
/// 0..1 of a source at a moment of the timeline.
pub fn level(p: &Project, s: &Sequence, of: Source, t: Time) -> Rs<f64> {
    let power = match of {
        Source::Clip(id) => sounding(s, id)?.into_iter().try_fold(0.0, |a, (_, c)| Ok::<_, String>(a + clip(p, c, t, 0)?))?,
        Source::Track(id) => track(p, s.audio.iter().find(|t| t.id == id).ok_or_else(|| format!("track:{id} is no sound track of this timeline"))?, t, 0)?,
        Source::Timeline => timeline(p, s, t, 0)?,
    };
    Ok(power.sqrt())
}
/// The last beat of what is heard of a source: how long ago (seconds of the timeline), its number in the recording from 0, its place in the bar.
pub fn beat(p: &Project, s: &Sequence, of: Source, t: Time, every: i64, offset: i64) -> Rs<Option<(f64, usize, u8)>> {
    let mut best: Option<(f64, usize, u8)> = None;
    let mut missing = None;
    for c in clips(s, of, Some(t))? {
        let Some(m) = p.media.get(&c.media).filter(|m| c.kind == ClipKind::Media && m.info.has_audio()) else { continue };
        let Some(h) = m.loudness_of(c.stream) else {
            missing = Some(format!("the sound of {} is not measured yet", m.name));
            continue;
        };
        let speed = c.speed_at(t);
        // (backwards and standing it has no beats)
        if speed < 1e-6 {
            continue;
        }
        let at = c.source_time(t);
        if let Some((i, b)) = h.beat(at, every, offset).filter(|b| b.1 >= begins(s, c)) {
            let since = (at - b).secs() / speed;
            if best.is_none_or(|x| since < x.0) {
                best = Some((since, i, h.beats[i].1))
            }
        }
    }
    match (best, missing) {
        (None, Some(w)) => Err(w),
        (b, _) => Ok(b),
    }
}
/// What a formula asks by a word of `HEARD`.
pub fn word(p: &Project, s: &Sequence, of: Source, t: Time, word: &str) -> Rs<f64> {
    Ok(match word {
        "level" => level(p, s, of, t)?,
        "db" => (20.0 * level(p, s, of, t)?.max(1e-12).log10()).max(FLOOR),
        // (long ago, where none came)
        "beat" => beat(p, s, of, t, 1, 0)?.map_or(1e6, |b| b.0),
        "beats" => beat(p, s, of, t, 1, 0)?.map_or(0.0, |b| b.1 as f64 + 1.0),
        "bar" => beat(p, s, of, t, 1, 0)?.map_or(0.0, |b| b.2 as f64 + 1.0),
        w => return Err(format!("nothing is heard by the name '{w}': there are {}", HEARD.join(", "))),
    })
}
pub fn ask(p: &Project, s: &Sequence, of: Source, t: Time, a: Ask) -> Rs<Told> {
    Ok(match a {
        Ask::Level => Told::Number(level(p, s, of, t)?),
        Ask::Beat { every, offset } => Told::Hit(beat(p, s, of, t, every, offset)?.map(|b| Hit { since: b.0, strength: 1.0, over: Some(b.0) })),
        Ask::Note { .. } | Ask::Controller { .. } => return Err("notes are played by @midi".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_are_those_of_the_sound() {
        let rate = 48_000;
        for db in [0.0f64, -6.0, -20.0, -50.0, -89.0] {
            let a = 10f64.powf(db / 20.0);
            let x: Vec<f32> = (0..rate).map(|i| (a * 2f64.sqrt() * (i as f64 * 440.0 * std::f64::consts::TAU / rate as f64).sin()) as f32).collect();
            // (of two channels one is silent: half of the power)
            for (ch, want) in [(vec![&x[..]], db), (vec![&x[..], &vec![0.0; rate][..]], db - 3.0103)] {
                let h = Heard::of(&ch, rate as u32);
                assert_eq!(h.levels.len(), 50);
                let got = 20.0 * h.level(Time::from_secs(0.5)).max(1e-9).log10();
                assert!((got - want).abs() < 0.3 || want < FLOOR, "{db}: {got} want {want}");
            }
        }
        let h = Heard::of(&[&[0.0; 4800]], 48_000);
        assert_eq!((h.levels.clone(), h.level(Time::ZERO)), (vec![0; 5], 0.0));
        assert_eq!(h.level(Time::from_secs(99.0)), 0.0);
        // a step: between the two middles it goes straight
        let h = Heard { levels: vec![0, 255, 255], ..Default::default() };
        assert!((h.level(Time::from_secs(0.02)) - 0.5).abs() < 1e-6 && h.level(Time::from_secs(0.01)) < 1e-6 && h.level(Time::from_secs(0.03)) > 0.999);
        assert!(h.level(Time::from_secs(0.0599)) > 0.999 && h.level(Time::from_secs(0.061)) == 0.0);
        let mut p = Heard { levels: (0..200).map(|i| i as u8).collect(), beats: vec![(Time::SECOND, 0), (Time::SECOND * 2, 1), (Time::SECOND * 3, 2)], fingerprint: 7, ..Default::default() };
        p.part(Time::SECOND * 2, Time::SECOND * 3);
        assert_eq!((p.levels, p.beats, p.fingerprint), ((100..150).map(|i| i as u8).collect::<Vec<_>>(), vec![(Time::ZERO, 1)], 0));
        let j = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Heard>(&j).unwrap(), h);
    }
    #[test]
    fn every_so_many_beats() {
        let s = Time::from_secs;
        // an upbeat, then bars of three
        let beats = (0..10).map(|i| (s(i as f64), ((i + 2) % 3) as u8)).collect();
        let h = Heard { beats, ..Default::default() };
        let at = |t: f64, every, offset| h.beat(s(t), every, offset).map(|b| b.1.secs());
        assert_eq!([at(4.5, 1, 0), at(4.5, 3, 0), at(4.5, 3, 1), at(3.99, 3, 0)], [Some(4.0), Some(4.0), Some(2.0), Some(1.0)]);
        assert_eq!([at(0.5, 3, 0), at(0.5, 1, 0), at(-0.5, 1, 0)], [None, Some(0.0), None]);
    }
}
