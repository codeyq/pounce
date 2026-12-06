//! Recordings on one clock: by timecode, by what they heard, by their marks or by hand. Used for external sound, for multicam clips and for
//! clips on a timeline.
use super::*;
use pn_audio::Assets;
use pn_audio::analysis::group::align_group;
use pn_audio::analysis::sync::{AssetSource, Features, MonoSource, SyncOpts, SyncResult, align as lay_beside, align_known, features_of};
use pn_model::edit as ed;

pub(super) const METHODS: &[&str] = &["auto", "timecode", "waveform", "clap", "in", "out", "marker", "start", "offset"];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_sync", title: "Synchronise recordings", zh: "同步素材", core: false, ro: false, destr: false, idem: false, ops: &["find", "attach", "nudge", "detach", "list", "align", "angles"],
            desc: "Puts recordings of one event on a common clock. method: auto (default: waveform where there is sound, else timecode), timecode (Broadcast Wave: to the sample of its time reference), waveform (same sound heard by different microphones; also finds how far the clocks drift apart), clap (the sticks of a slate: the frame in which they close, and the sound of it; for cameras that heard nothing. Of a sound file with several claps the marks say which), in / out (source marks), marker (that of the clips that show it, on any timeline; of align: of the clip itself; marker names one where there are several), start, offset (offsets in seconds). op=find(ids, method, reference?, max_offset=600) returns for every item its start, drift, confidence (above 0.5 is safe) and evidence, and what did not match; changes nothing ; attach(ids: pictures and sound files, or ids of pictures + sounds, mode=replace|append) keeps external sound with the pictures: wherever they are placed it is laid under them, in place of their own sound or beside it ; nudge(ids, sounds?, by: \"5ms\", \"-0.2\", \"3smp\" of the sound) moves it against the picture, positive = later ; detach(ids, sounds?) ; list(ids?) what is attached ; align(clips, reference?, method, mode=move|slip) brings clips on a timeline into sync with the reference clip; what does not match is left in place and named. distances: metres from each microphone to the event, for the time the sound takes (343 m/s). ; angles(at?): what was recorded at the time of what lies on the timeline there, by timecode, with its own time then and until when it runs (place mode=synced_angle lays one over it).",
            schema: || obj(json!({"at": time_s(), "ids": strs("media ids"), "sounds": strs("media ids of sound files"), "clips": clips_s(), "method": en(METHODS, "How."), "reference": st("Media (for align: clip) whose clock counts; default: the longest recording, for align the first clip."), "max_offset": num("Largest offset searched, seconds (default 600)."), "offsets": nums("method=offset: second of the common clock at which each of ids begins."), "distances": nums("Metres from each microphone to the event, in the order of ids."), "marker": st("method=marker: the name of the marker that counts."), "least": num("Confidence below which nothing is matched (default 0.5)."), "mode": en(&["replace", "append", "move", "slip"], "attach: replace (default) or append; align: move (default) or slip."), "by": dur_s("Amount."), "timeline": tl_s()})), run }.into(),
    ]
}
/// Where a recording lies on the common clock, and how that is known.
#[derive(Clone, Debug)]
pub(super) struct Found {
    pub media: Id,
    pub at: Time,
    /// Its seconds per second of the common clock.
    pub speed: f64,
    pub method: &'static str,
    pub confidence: f32,
    pub evidence: Value,
}
impl Found {
    pub fn json(&self, p: &Project) -> Value {
        let name = p.media_item(self.media).map_or("", |m| m.name.as_str());
        let mut o = json!({"media": mid(self.media), "name": name, "at_s": (self.at.secs() * 1e7).round() / 1e7, "method": self.method, "confidence": (self.confidence as f64 * 100.0).round() / 100.0, "evidence": self.evidence});
        if self.speed != 1.0 {
            o["drift_ppm"] = json!(((1.0 / self.speed - 1.0) * 1e8).round() / 100.0)
        }
        o
    }
}
#[derive(Default)]
pub(super) struct Sync {
    pub found: Vec<Found>,
    /// Media and why they have no place.
    pub unmatched: Vec<(Id, String)>,
    pub reference: Id,
}
impl Sync {
    pub fn json(&self, p: &Project) -> Value {
        let un: Vec<Value> = self
            .unmatched
            .iter()
            .map(|(m, why)| json!({"media": mid(*m), "name": p.media_item(*m).map_or("", |m| m.name.as_str()), "why": why}))
            .collect();
        json!({"reference": mid(self.reference), "items": self.found.iter().map(|f| f.json(p)).collect::<Vec<_>>(), "unmatched": un})
    }
    pub fn of(&self, m: Id) -> Option<&Found> {
        self.found.iter().find(|f| f.media == m)
    }
}
#[derive(Clone)]
pub(super) struct How {
    pub method: String,
    pub reference: Option<Id>,
    pub max_offset: f64,
    pub offsets: Vec<f64>,
    pub distances: Vec<f64>,
    pub least: f32,
    pub marker: Option<String>,
}
impl How {
    pub fn of(a: &Args, reference: Option<Id>) -> Result<How> {
        let nums = |k: &str| a.list(k).iter().map(|v| v.as_f64().with_context(|| format!("'{k}': {v} is not a number"))).collect::<Result<Vec<f64>>>();
        let max = a.f64("max_offset").unwrap_or(600.0);
        ensure!((0.1..=86400.0).contains(&max), "max_offset is {max}: use 0.1 to 86400 seconds");
        let least = a.f64("least").unwrap_or(0.5);
        ensure!((0.0..=1.0).contains(&least), "least is {least}: use 0 to 1");
        let distances = nums("distances")?;
        ensure!(distances.iter().all(|d| (0.0..=2000.0).contains(d)), "distances are metres, 0 to 2000");
        Ok(How { method: a.str("method").unwrap_or("auto").into(), reference, max_offset: max, offsets: nums("offsets")?, distances, least: least as f32, marker: a.str("marker").map(str::to_string) })
    }
}
/// Metres per second, in air at 20 °C.
const SOUND: f64 = 343.0;

/// Start timecode as time of the day. Rates that run at the same speed are compared frame by frame; of others the label is all there is.
pub(super) struct Code {
    frames: i64,
    rate: FrameRate,
    drop: bool,
    /// What its time reference says beyond the frame (sound that counts its samples from midnight).
    rest: Time,
    /// How long it runs.
    long: Time,
}
impl Code {
    /// Its first frame: number, of which rate, drop frame.
    pub fn shown(&self) -> (i64, FrameRate, bool) {
        (self.frames, self.rate, self.drop)
    }
}
pub(super) fn code(m: &MediaItem) -> Option<Code> {
    let rate = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).filter(|r| r.num > 0 && r.den > 0)?;
    let frames = m.info.start_tc?;
    let samples = reference_samples(m).map(|(n, sr)| Time::from_scale(n, sr) - rate.from_frame(frames));
    Some(Code { frames, rate, drop: m.info.drop_frame, rest: samples.filter(|r| r.abs() <= rate.frame_dur()).unwrap_or_default(), long: length(m) })
}
/// The time reference of a Broadcast Wave file: samples since midnight, and how many are a second.
fn reference_samples(m: &MediaItem) -> Option<(i64, i64)> {
    let n = m.info.meta.get("bext.time_reference")?.parse().ok()?;
    let sr = m.info.audio.first().filter(|_| !m.info.has_video())?.sample_rate;
    (sr > 0).then_some((n, sr as i64))
}
/// Which of them are of the next day: timecode begins again at midnight. More than twelve hours from the first to the last may be a night or a long day: the day ends where nothing was recorded
/// for the longest time.
fn next_day(codes: &[&Code]) -> Vec<bool> {
    const DAY: Time = Time(Time::SECOND.0 * 86400);
    let begins = |i: usize| Time::from_scale(codes[i].frames, codes[i].rate.nominal().max(1));
    let mut v: Vec<usize> = (0..codes.len()).collect();
    v.sort_by_key(|i| begins(*i));
    let mut next = vec![false; codes.len()];
    let (Some(first), Some(last)) = (v.first(), v.last()) else { return next };
    if begins(*last) - begins(*first) <= DAY / 2 {
        return next;
    }
    // what each arrangement takes from its beginning to its end; the latest ends of those behind, and of those before, a day later
    let mut behind: Vec<Time> = v.iter().map(|i| begins(*i) + codes[*i].long).collect();
    let mut before = Time::ZERO;
    let ends = behind.clone();
    (1..v.len()).rev().for_each(|k| behind[k - 1] = behind[k - 1].max(behind[k]));
    let takes: Vec<Time> = (0..v.len())
        .map(|k| {
            let t = behind[k].max(before) - begins(v[k]);
            before = before.max(ends[k] + DAY);
            t
        })
        .collect();
    let k = (0..v.len()).min_by_key(|k| takes[*k]).unwrap_or(0);
    v[..k].iter().for_each(|i| next[*i] = true);
    next
}
/// Times of the day of several items, comparable with each other, and whether they count alike.
pub(super) fn clock_times(codes: &[&Code]) -> (Vec<Time>, bool) {
    on_clock(codes, &next_day(codes))
}
/// The same where it is known which of them are of the next day.
fn on_clock(codes: &[&Code], next: &[bool]) -> (Vec<Time>, bool) {
    let real = |r: FrameRate| r.num as i64 * 1000 / r.den.max(1) as i64;
    let alike = |a: &Code, b: &Code| a.drop == b.drop && (real(a.rate) % real(b.rate) == 0 || real(b.rate) % real(a.rate) == 0);
    let Some(first) = codes.first() else { return (vec![], true) };
    let same = codes.iter().all(|c| alike(c, first));
    // by their frames; over midnight each begins again by its own
    let ran = |i: usize| codes[i].rest + codes[i].rate.from_frame(codes[i].frames) + if next[i] { ed::day_of_timecode(codes[i].rate, codes[i].drop) } else { Time::ZERO };
    let mut v: Vec<Time> = (0..codes.len()).map(ran).collect();
    if !same {
        // clocks that count differently show the same time of the day (drop frame keeps with it): what they show counts, and from there their frames, as long as
        // something that counts alike is running
        let shown = |i: usize| Time::from_scale(codes[i].frames, codes[i].rate.nominal().max(1)) + Time::SECOND * if next[i] { 86400 } else { 0 };
        let mut order: Vec<usize> = (0..codes.len()).filter(|i| !codes[*i].drop).collect();
        order.sort_by_key(|i| shown(*i));
        let mut runs: Vec<(usize, Time)> = vec![];
        for i in order {
            let end = shown(i) + codes[i].long;
            match runs.iter_mut().find(|r| alike(codes[r.0], codes[i]) && shown(i) <= r.1 + Time::SECOND) {
                Some(r) => {
                    v[i] = shown(r.0) + codes[r.0].rest + (ran(i) - ran(r.0));
                    r.1 = r.1.max(end)
                }
                None => {
                    v[i] = shown(i) + codes[i].rest;
                    runs.push((i, end))
                }
            }
        }
    }
    (v, same)
}
/// When it was recorded by its file, seconds (for what has no timecode): good to some seconds.
pub(super) fn recorded_at(m: &MediaItem) -> Option<f64> {
    let t = ["date", "creation_time"].iter().find_map(|k| m.info.meta.get(*k))?;
    let n: Vec<f64> = t.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).take(6).filter_map(|s| s.parse().ok()).collect();
    if n.len() < 6 {
        return None;
    }
    // days since 1970 (civil calendar)
    let (y, m0, d) = (n[0] as i64 - (n[1] <= 2.0) as i64, n[1] as i64, n[2] as i64);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m0 + if m0 > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    Some(days as f64 * 86400.0 + n[3] * 3600.0 + n[4] * 60.0 + n[5])
}
pub(super) fn length(m: &MediaItem) -> Time {
    let v = m.info.video.first().filter(|_| !m.info.is_still()).map_or(Time::ZERO, |v| v.duration);
    let a = m.info.audio.first().map_or(Time::ZERO, |a| a.start + a.duration);
    v.max(a).max(m.info.duration)
}
/// A recording as the aligner reads it.
pub(super) fn sound_of(app: &App, m: &MediaItem) -> Result<AssetSource> {
    ensure!(!m.offline, "'{}' is offline; relink it", m.name);
    ensure!(m.info.has_audio(), "'{}' has no sound", m.name);
    let x = app.engine.sound.assets.get(m, 0, 48000).with_context(|| format!("the sound of '{}' cannot be read", m.name))?;
    AssetSource::new(x).with_context(|| format!("the sound of '{}' cannot be read", m.name))
}
/// A stretch of what a recording heard, as the aligner reads it: it waits for no more of the file than that.
pub(super) struct Stretch {
    of: std::sync::Arc<dyn pn_media::AudioAsset>,
    from: i64,
    n: i64,
}
const HZ: i64 = 48000;
impl Stretch {
    fn new(app: &App, m: &MediaItem, from: Time, to: Time) -> Option<Stretch> {
        let of = app.engine.sound.assets.get(m, 0, HZ as u32).filter(|_| !m.offline && m.info.has_audio())?;
        let (a, b) = (from.max(Time::ZERO).to_scale(HZ), to.to_scale(HZ).min(of.frames()));
        (b - a >= HZ && of.wait_ready(0).is_ok() && of.wait_ready(b).is_ok()).then_some(Stretch { of, from: a, n: b - a })
    }
}
impl MonoSource for Stretch {
    fn frames(&self) -> i64 {
        self.n
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        let c = self.of.channels().max(1) as usize;
        let mut buf = vec![0.0f32; out.len() * c];
        self.of.read(self.from + start, &mut buf);
        for (i, (o, f)) in out.iter_mut().zip(buf.chunks_exact(c)).enumerate() {
            let inside = (0..self.n).contains(&(start + i as i64));
            *o = if inside { f.iter().sum::<f32>() / c as f32 } else { 0.0 }
        }
    }
}
/// Where one recording begins in the time of another, by what both heard.
#[derive(Copy, Clone, Debug)]
pub(super) struct Heard {
    pub at: Time,
    pub confidence: f32,
    /// There is no other place where it sounds nearly as alike. (Music of a machine repeats itself: then the sound does not say where it lies.)
    pub alone: bool,
}
/// As much of a recording as is listened to for its place.
const LISTEN: Time = Time(Time::SECOND.0 * 90);
fn told(r: Option<SyncResult>, a: &Stretch, b: &Stretch) -> Option<Heard> {
    let r = r.filter(|r| r.confidence >= 0.5)?;
    // (at the middle of what was listened to: clocks drift apart)
    let mid = b.n as f64 / 2.0;
    Some(Heard { at: Time::from_secs((a.from as f64 + r.map(mid) - mid - b.from as f64) / HZ as f64), confidence: r.confidence, alone: r.alone })
}
/// `b` in the time of `a`, not further than `reach` from where it is thought to begin. `about`: the moment of `b` around which is listened; None: the middle of what both have.
pub(super) fn heard(app: &App, a: &MediaItem, b: &MediaItem, guess: Time, reach: Time, about: Option<Time>) -> Option<Heard> {
    let (la, lb) = (length(a), length(b));
    let (x, y) = (Time::ZERO.max(Time::ZERO - guess - reach), lb.min(la - guess + reach));
    let mid = about.unwrap_or_else(|| (Time::ZERO.max(Time::ZERO - guess) + lb.min(la - guess)) / 2).clamp(x, y.max(x));
    let (from, to) = (x.max(mid - LISTEN / 2), y.min(mid + LISTEN / 2));
    let b_ = Stretch::new(app, b, from, to)?;
    let a_ = Stretch::new(app, a, from + guess - reach, to + guess + reach)?;
    let secs = b_.n as f64 / HZ as f64;
    let o = SyncOpts { max_offset: 2.0 * reach.secs() + secs, min_overlap: (secs * 0.4).clamp(1.5, 20.0) };
    let h = told(lay_beside(&a_, &b_, HZ as u32, &o), &a_, &b_)?;
    ((h.at - guess).abs() <= reach + Time::SECOND / 10).then_some(h)
}
/// All that a recording heard, for looking in it for others.
pub(super) struct Whole(Stretch, Features);
impl Whole {
    pub fn of(app: &App, m: &MediaItem) -> Option<Whole> {
        let s = Stretch::new(app, m, Time::ZERO, length(m))?;
        let f = features_of(&s, HZ as u32);
        Some(Whole(s, f))
    }
    /// Where `b` begins in it, wherever that is.
    pub fn find(&self, app: &App, b: &MediaItem) -> Option<Heard> {
        let mid = length(b) / 2;
        let b_ = Stretch::new(app, b, mid - LISTEN / 2, mid + LISTEN / 2)?;
        let (f, secs) = (features_of(&b_, HZ as u32), b_.n as f64 / HZ as f64);
        let o = SyncOpts { max_offset: self.0.n as f64 / HZ as f64 + secs, min_overlap: (secs * 0.6).clamp(3.0, 20.0) };
        told(align_known(&self.0, &b_, &self.1, &f, HZ as u32, &o), &self.0, &b_)
    }
}
pub(super) fn place_all(app: &App, c: &Ctx, p: &Project, ids: &[Id], how: &How) -> Result<Sync> {
    ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
    let mut items = vec![];
    for (i, id) in ids.iter().enumerate() {
        ensure!(!ids[..i].contains(id), "media:{id} is given twice");
        items.push(p.media_item(*id).with_context(|| format!("no media:{id}"))?.clone());
    }
    let counted = |v: &[f64], what: &str| {
        ensure!(v.len() == ids.len(), "'{what}' has {} values for {} items", v.len(), ids.len());
        Ok(())
    };
    if !how.distances.is_empty() {
        counted(&how.distances, "distances")?;
    }
    if let Some(r) = how.reference {
        ensure!(ids.contains(&r), "the reference media:{r} is not one of 'ids'");
    }
    let mut out = match how.method.as_str() {
        "timecode" => by_timecode(&items),
        "waveform" => by_waveform(app, c, &items, how)?,
        "clap" => by_clap(app, c, &items)?,
        "in" | "out" => by_mark(&items, how.method == "in"),
        "marker" => by_marker(p, &items, how.marker.as_deref()),
        "start" => Sync { found: items.iter().map(|m| plain(m, Time::ZERO, "start", 0.0, json!({}))).collect(), reference: ids[0], ..Default::default() },
        "offset" => {
            counted(&how.offsets, "offsets")?;
            let found = items.iter().zip(&how.offsets).map(|(m, o)| plain(m, Time::from_secs(*o), "offset", 1.0, json!({}))).collect();
            Sync { found, reference: ids[0], ..Default::default() }
        }
        _ => by_anything(app, c, &items, how)?,
    };
    // the clock of the one that was asked for, else the earliest begins at 0
    if let Some(want) = how.reference {
        let Some(r) = out.of(want).cloned() else {
            let why = out.unmatched.iter().find(|u| u.0 == want).map_or("nothing places it", |u| u.1.as_str());
            bail!("the reference {} '{}' cannot be placed: {why}", mid(want), p.media_item(want).map_or("", |m| m.name.as_str()))
        };
        out.reference = r.media;
        out.found.iter_mut().for_each(|f| f.at -= r.at);
    }
    Ok(out)
}
fn plain(m: &MediaItem, at: Time, method: &'static str, confidence: f32, evidence: Value) -> Found {
    Found { media: m.id, at, speed: 1.0, method, confidence, evidence }
}
fn by_timecode(items: &[std::sync::Arc<MediaItem>]) -> Sync {
    let mut out = Sync { reference: items[0].id, ..Default::default() };
    let have: Vec<(&MediaItem, Code)> = items.iter().filter_map(|m| code(m).map(|c| (&**m, c))).collect();
    let (times, same) = clock_times(&have.iter().map(|x| &x.1).collect::<Vec<_>>());
    let first = times.iter().min().copied().unwrap_or_default();
    for ((m, k), t) in have.iter().zip(&times) {
        let mut e = json!({"timecode": k.rate.timecode(k.frames, k.drop), "rate": k.rate.to_string()});
        if let Some((n, sr)) = reference_samples(m) {
            e["time_reference"] = json!(format!("{n} samples at {sr} Hz"));
        }
        if !same {
            e["note"] = json!("timecodes that count differently: compared by the time that they show, good to a few frames");
        }
        out.found.push(plain(m, *t - first, "timecode", if same { 0.9 } else { 0.6 }, e));
    }
    out.unmatched = items.iter().filter(|m| code(m).is_none()).map(|m| (m.id, "it has no timecode".into())).collect();
    out.reference = have.iter().zip(&times).find(|x| *x.1 == first).map_or(out.reference, |x| x.0.0.id);
    out
}
fn by_mark(items: &[std::sync::Arc<MediaItem>], first: bool) -> Sync {
    let mut out = Sync { reference: items[0].id, ..Default::default() };
    for m in items {
        match if first { m.mark_in } else { m.mark_out } {
            Some(t) => out.found.push(plain(m, -t, if first { "in" } else { "out" }, 1.0, json!({"mark_s": t.secs()}))),
            None => out.unmatched.push((m.id, format!("it has no {} point", if first { "in" } else { "out" }))),
        }
    }
    out
}
/// The clap of a slate. What the picture shows is known to a frame; where the recording heard it too, to the sample of its sound.
fn by_clap(app: &App, c: &Ctx, items: &[std::sync::Arc<MediaItem>]) -> Result<Sync> {
    use pn_audio::analysis::clap::claps;
    const HZ: i64 = 48_000;
    let mut out = Sync { reference: items[0].id, ..Default::default() };
    for (i, m) in items.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        let (a, b) = (i as f64 / items.len() as f64, (i + 1) as f64 / items.len() as f64);
        let progress = |x: f64| (c.progress)(a + (b - a) * 0.9 * x, &format!("slate of {}", m.name));
        let film = m.info.has_video() && !m.info.is_still() && !m.offline;
        let seen = if film { super::vision::clap_of(m, &progress, &|| (c.cancelled)())? } else { None };
        let sound = sound_of(app, m);
        // around the frame in which they close; else where the marks say, else all of it
        let (from, to) = match &seen {
            Some(s) => (s.at - s.frame * 3, s.at + s.frame * 2),
            None => (m.mark_in.unwrap_or(Time::ZERO), m.mark_out.unwrap_or(length(m))),
        };
        let heard = sound.as_ref().map(|s| claps(s, HZ as u32, from.max(Time::ZERO).to_scale(HZ) - if seen.is_some() { HZ / 4 } else { 0 }, to.to_scale(HZ) + if seen.is_some() { HZ / 4 } else { 0 })).unwrap_or_default();
        let near = |x: &&pn_audio::analysis::clap::Clap| seen.as_ref().is_none_or(|_| (from.to_scale(HZ)..=to.to_scale(HZ)).contains(&x.at));
        let best = heard.iter().find(near);
        let round = |t: Time| (t.secs() * 1e6).round() / 1e6;
        match (seen, best) {
            (Some(s), Some(h)) => {
                let at = Time::from_scale(h.at, HZ);
                let e = json!({"clap_s": round(at), "seen_s": round(s.at), "slate": s.slate, "heard": true});
                out.found.push(plain(m, -at, "clap", s.sure.max(h.sure).max(0.6), e))
            }
            (Some(s), None) => out.found.push(plain(m, -s.at, "clap", s.sure, json!({"clap_s": round(s.at), "slate": s.slate, "heard": false, "note": "good to a frame"}))),
            (None, Some(h)) => {
                let others: Vec<f64> = heard.iter().filter(|x| x.at != h.at && x.sure >= 0.7 * h.sure).map(|x| round(Time::from_scale(x.at, HZ))).collect();
                if others.is_empty() {
                    let at = Time::from_scale(h.at, HZ);
                    out.found.push(plain(m, -at, "clap", h.sure, json!({"clap_s": round(at), "heard": true})))
                } else {
                    let mut all = others;
                    all.push(round(Time::from_scale(h.at, HZ)));
                    all.sort_by(f64::total_cmp);
                    let list: Vec<String> = all.iter().take(6).map(|t| format!("{t:.2} s")).collect();
                    out.unmatched.push((m.id, format!("it has {} claps ({}): in and out around one say which", all.len(), list.join(", "))))
                }
            }
            (None, None) => out.unmatched.push((m.id, if film { "no slate that claps is seen in it, and no clap is heard" } else { "no clap is heard in it" }.into())),
        }
    }
    Ok(out)
}
/// Markers belong to what the clips show: the moment of the recording that one stands at.
fn by_marker(p: &Project, items: &[std::sync::Arc<MediaItem>], name: Option<&str>) -> Sync {
    let mut out = Sync { reference: items[0].id, ..Default::default() };
    for m in items {
        let clips = p.sequences.values().flat_map(|s| s.video.iter().chain(&s.audio)).flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media && c.media == m.id);
        let at: Vec<(Time, String)> = clips.flat_map(|c| c.markers.iter().filter(|k| !k.off).map(move |k| (c.source_time(ed::at(c, k)), k.name.clone()))).collect();
        match one_marker(at, name) {
            Ok((t, name)) => out.found.push(plain(m, -t, "marker", 1.0, json!({"marker": name, "marker_s": t.secs()}))),
            Err(why) => out.unmatched.push((m.id, if why.is_empty() { "none of its clips has a marker".into() } else { why })),
        }
    }
    out
}
/// The marker that counts: the one of that name, or the only one. "": there is none.
fn one_marker(mut at: Vec<(Time, String)>, name: Option<&str>) -> std::result::Result<(Time, String), String> {
    if let Some(n) = name {
        if !at.is_empty() && !at.iter().any(|x| x.1.eq_ignore_ascii_case(n)) {
            return Err(format!("it has no marker '{n}'"));
        }
        at.retain(|x| x.1.eq_ignore_ascii_case(n))
    }
    at.sort();
    // (linked clips, and the same one on several timelines)
    at.dedup_by(|b, a| b.1 == a.1 && (b.0 - a.0).abs() < Time::SECOND / 1000);
    match &at[..] {
        [] => Err(String::new()),
        [x] => Ok(x.clone()),
        v if name.is_some() => Err(format!("it has {} markers '{}'", v.len(), v[0].1)),
        v => Err(format!("it has {} markers ({}): marker says which", v.len(), v.iter().take(4).map(|x| x.1.as_str()).collect::<Vec<_>>().join(", "))),
    }
}
fn by_waveform(app: &App, c: &Ctx, items: &[std::sync::Arc<MediaItem>], how: &How) -> Result<Sync> {
    let mut out = Sync { reference: items[0].id, ..Default::default() };
    let mut heard: Vec<(usize, AssetSource)> = vec![];
    for (i, m) in items.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(0.3 * i as f64 / items.len() as f64, &format!("reading the sound of {}", m.name));
        match sound_of(app, m) {
            Ok(s) if s.frames() >= 48000 => heard.push((i, s)),
            Ok(_) => out.unmatched.push((m.id, "it is shorter than a second".into())),
            Err(e) => out.unmatched.push((m.id, format!("{e:#}"))),
        }
    }
    let reference = how.reference.and_then(|r| heard.iter().position(|(i, _)| items[*i].id == r));
    let list: Vec<&dyn MonoSource> = heard.iter().map(|(_, s)| s as &dyn MonoSource).collect();
    let o = SyncOpts { max_offset: how.max_offset, ..Default::default() };
    let (first, places) = align_group(&list, 48000, reference, &o, how.least, &|f| (c.progress)(0.3 + 0.7 * f, "comparing sound"), &|| (c.cancelled)());
    ensure!(!(c.cancelled)(), "cancelled");
    // two devices with timecode: what that says is evidence
    let codes: Vec<Option<Code>> = heard.iter().map(|(i, _)| code(&items[*i])).collect();
    for (k, (i, s)) in heard.iter().enumerate() {
        let m = &items[*i];
        let Some(x) = places[k] else {
            out.unmatched.push((m.id, "nothing in its sound matches the others".into()));
            continue;
        };
        let far = how.distances.get(*i).copied().unwrap_or(0.0) / SOUND;
        // a clock that is 2 ms off at the end is another clock; below that the sound is played as it was recorded
        let drifts = (x.speed - 1.0).abs() * s.frames() as f64 / 48000.0 > 0.002;
        let speed = if drifts { x.speed } else { 1.0 };
        let mid_s = s.frames() as f64 / 96000.0;
        let at = if drifts { x.at } else { x.common(mid_s) - mid_s } + far;
        let mut e = json!({"with": mid(items[heard[x.with].0].id), "overlap_s": (x.overlap * 10.0).round() / 10.0, "places": format!("{} of {}", x.matched, x.examined), "scatter_ms": (x.residual_ms as f64 * 1000.0).round() / 1000.0});
        if k == first {
            e = json!({"reference": true});
        }
        if far > 0.0 {
            e["sound_delay_ms"] = json!((far * 1e5).round() / 100.0);
        }
        if let Some((ms, over)) = x.check {
            e["check_ms"] = json!((ms as f64 * 1000.0).round() / 1000.0);
            e["check_over"] = json!(mid(items[heard[over].0].id));
        }
        if let (Some(a), Some(b), true) = (&codes[first], &codes[k], k != first) {
            let (t, same) = clock_times(&[a, b]);
            if same {
                e["timecode_differs_ms"] = json!((((t[1] - t[0]).secs() - at) * 1e5).round() / 100.0);
            }
        }
        out.found.push(Found { media: m.id, at: Time::from_secs(at), speed, method: "waveform", confidence: x.confidence, evidence: e });
    }
    out.reference = heard.get(first).map_or(out.reference, |h| items[h.0].id);
    Ok(out)
}
/// Sound first; what it cannot place goes by timecode where that links it with something that was placed.
fn by_anything(app: &App, c: &Ctx, items: &[std::sync::Arc<MediaItem>], how: &How) -> Result<Sync> {
    let mut out = by_waveform(app, c, items, how)?;
    let placed: Vec<(Found, Code)> = out.found.iter().filter_map(|f| Some((f.clone(), code(items.iter().find(|m| m.id == f.media)?)?))).collect();
    let mut left = vec![];
    // (two alone may be nearer over midnight than on the day of all of them)
    let all: Vec<(Id, Code)> = items.iter().filter_map(|m| Some((m.id, code(m)?))).collect();
    let next: std::collections::HashMap<Id, bool> = all.iter().map(|x| x.0).zip(next_day(&all.iter().map(|x| &x.1).collect::<Vec<_>>())).collect();
    for (id, why) in std::mem::take(&mut out.unmatched) {
        let m = items.iter().find(|m| m.id == id).and_then(|m| code(m).map(|k| (m, k)));
        let anchor = placed.first().filter(|_| !placed.is_empty());
        match (m, anchor) {
            (Some((m, k)), Some((f, a))) => {
                let (t, same) = on_clock(&[a, &k], &[next[&f.media], next[&id]]);
                let e = json!({"timecode": k.rate.timecode(k.frames, k.drop), "with": mid(f.media), "sound": why});
                out.found.push(plain(m, f.at + (t[1] - t[0]), "timecode", if same { 0.8 } else { 0.5 }, e));
            }
            _ => left.push((id, why)),
        }
    }
    out.unmatched = left;
    // no sound anywhere matched anything
    if out.found.len() < 2 && items.len() > 1 {
        let t = by_timecode(items);
        if t.found.len() > out.found.len() {
            return Ok(t);
        }
    }
    Ok(out)
}

fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    let sounds: Vec<Id> = a.ids("sounds", "media")?;
    crate::there::media(&p, &ids)?;
    crate::there::media(&p, &sounds)?;
    match a.op() {
        "angles" => {
            let seq = app.seq(a)?;
            let t = seq.rate.snap_down(a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq)));
            let of = |x: &super::by_code::Angle| json!({"media": mid(x.media), "name": p.media_item(x.media).map_or("", |m| m.name.as_str()), "source_s": (x.source.secs() * 1e6).round() / 1e6, "until": time_json(&seq, seq.rate.snap_down(x.until)), "shown": x.here});
            Ok(json!({"at": time_json(&seq, t), "angles": super::by_code::angles(&p, &seq, t).iter().map(of).collect::<Vec<_>>()}).into())
        }
        "find" => {
            let how = How::of(a, a.opt_id("reference")?)?;
            let s = place_all(app, c, &p, &ids, &how)?;
            let mut o = s.json(&p);
            // ready for multicam(op=create, offsets=...)
            o["offsets"] = json!(ids.iter().map(|i| s.of(*i).map(|f| f.at.secs())).collect::<Vec<_>>());
            Ok(o.into())
        }
        "attach" => attach(app, c, a, &p, ids, sounds),
        "list" => {
            let all: Vec<Id> = if ids.is_empty() { p.media.keys().copied().collect() } else { ids };
            let v: Vec<Value> = all.iter().filter_map(|i| p.media_item(*i)).filter(|m| !m.synced.is_empty()).map(|m| json!({"media": mid(m.id), "name": m.name, "sound": m.synced.iter().map(|s| attached(&p, s)).collect::<Vec<_>>()})).collect();
            Ok(json!({"items": v}).into())
        }
        "align" => align(app, c, a, &p),
        op => {
            ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
            for m in ids.iter().filter_map(|i| p.media_item(*i)) {
                let has: Vec<String> = m.synced.iter().map(|s| mid(s.media)).collect();
                if let Some(s) = sounds.iter().find(|s| !m.synced.iter().any(|x| x.media == **s)) {
                    bail!("'{}' has no external sound {}; it has {}", m.name, mid(*s), if has.is_empty() { "none".into() } else { has.join(", ") })
                }
            }
            // (samples of the sound that is moved)
            let samples = a.str("by").and_then(|s| s.trim().strip_suffix("smp")?.trim().parse::<i64>().ok());
            let by = match (op, samples) {
                ("nudge", Some(n)) => {
                    let moved = sounds.first().copied().or_else(|| p.media_item(ids[0])?.synced.first().map(|s| s.media)).and_then(|i| p.media_item(i)).with_context(|| format!("'{}' has no external sound", p.media_item(ids[0]).map_or("", |m| m.name.as_str())))?;
                    Time::from_scale(n, moved.info.audio.first().map_or(48000, |x| x.sample_rate.max(1)) as i64)
                }
                ("nudge", None) => a.dur("by", p.active().map_or(p.default_rate, |s| s.rate))?.context("by is required (\"5ms\", \"-0.02\", \"3smp\")")?,
                _ => Time::ZERO,
            };
            let (r, info) = app.mutate(a, if op == "nudge" { "Move external sound" } else { "Detach sound" }, |p| {
                let mut v = vec![];
                for id in &ids {
                    let which: Vec<Option<Id>> = if sounds.is_empty() { vec![None] } else { sounds.iter().map(|s| Some(*s)).collect() };
                    for w in which {
                        if op == "nudge" {
                            for (s, at) in ed::nudge_synced(p, *id, w, by)? {
                                v.push(json!({"media": mid(*id), "sound": mid(s), "at_s": at.secs()}));
                            }
                        } else {
                            v.push(json!({"media": mid(*id), "detached": ed::detach_sound(p, *id, w)?}));
                        }
                    }
                }
                Ok(v)
            })?;
            Ok(with(info, json!({"items": r, "note": "clips that are placed from now on; those on timelines keep the sound they have"})).into())
        }
    }
}
fn attached(p: &Project, s: &SyncedSound) -> Value {
    let name = p.media_item(s.media).map_or("(removed)", |m| m.name.as_str());
    let mut o = json!({"media": mid(s.media), "name": name, "at_s": s.at.secs(), "mode": if s.replace { "replace" } else { "append" }, "method": s.method, "confidence": s.confidence});
    if s.speed != 1.0 {
        o["speed"] = json!(s.speed)
    }
    o
}
fn attach(app: &App, c: &Ctx, a: &Args, p: &Project, ids: Vec<Id>, sounds: Vec<Id>) -> Result<Out> {
    ensure!(a.str("mode").is_none_or(|m| ["replace", "append"].contains(&m)), "mode of attach is replace or append");
    let replace = a.str("mode") != Some("append");
    let item = |i: Id| p.media_item(i).with_context(|| format!("no media:{i}"));
    // sound files among ids are sounds when none are named
    let (mut pictures, mut heard) = (vec![], sounds.clone());
    for id in &ids {
        if sounds.is_empty() && !item(*id)?.info.has_video() { heard.push(*id) } else { pictures.push(*id) }
    }
    ensure!(!pictures.is_empty(), "no picture among 'ids' to keep sound with");
    ensure!(!heard.is_empty(), "no sound file to attach: give it in 'ids' or 'sounds'");
    let mut all = pictures.clone();
    all.extend(heard.iter().filter(|s| !pictures.contains(s)));
    let mut how = How::of(a, a.opt_id("reference")?)?;
    // offsets of the sounds against their picture
    if how.method == "offset" && how.offsets.len() == heard.len() && pictures.len() == 1 {
        let o = how.offsets.clone();
        how.offsets = [0.0].into_iter().chain(heard.iter().zip(&o).filter(|(s, _)| !pictures.contains(s)).map(|x| *x.1)).collect();
    }
    let s = place_all(app, c, p, &all, &how)?;
    let mut pairs: Vec<(Id, SyncedSound, f64)> = vec![];
    for v in &pictures {
        let Some(f) = s.of(*v) else { continue };
        let long = length(item(*v)?);
        for h in heard.iter().filter(|h| *h != v) {
            let Some(g) = s.of(*h) else { continue };
            // the picture's clock: second of the picture at which the sound begins
            let at = Time::from_secs((g.at - f.at).secs() * f.speed);
            let speed = g.speed / f.speed;
            let end = at + Time::from_secs(length(item(*h)?).secs() / speed);
            let over = (end.min(long) - at.max(Time::ZERO)).secs();
            if over > 0.0 {
                let of = if g.method == "waveform" { [item(*v)?.info.fingerprint, item(*h)?.info.fingerprint] } else { [0; 2] };
                let sound = SyncedSound { media: *h, at, speed, replace, method: g.method.into(), confidence: g.confidence.min(f.confidence), of };
                pairs.push((*v, sound, over));
            }
        }
    }
    let lonely = |v: &[Id], of: &dyn Fn(Id) -> bool| v.iter().filter(|i| !of(**i)).map(|i| json!({"media": mid(*i), "name": item(*i).map_or("", |m| m.name.as_str()), "why": s.unmatched.iter().find(|u| u.0 == *i).map_or("nothing was recorded at the same time".to_string(), |u| u.1.clone())})).collect::<Vec<_>>();
    let mut un = lonely(&pictures, &|i| pairs.iter().any(|x| x.0 == i));
    un.extend(lonely(&heard, &|i| pairs.iter().any(|x| x.1.media == i)));
    ensure!(!pairs.is_empty(), "nothing was attached: {}", un.iter().map(|u| format!("{} ({})", u["name"].as_str().unwrap_or(""), u["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    let (_, info) = app.mutate(a, "Attach sound", |p| {
        for (v, x, _) in &pairs {
            ed::attach_sound(p, *v, x.clone())?;
        }
        Ok(())
    })?;
    let items: Vec<Value> = pairs
        .iter()
        .map(|(v, x, over)| {
            let mut o = attached(p, x);
            o["picture"] = json!(mid(*v));
            o["overlap_s"] = json!((over * 100.0).round() / 100.0);
            o["evidence"] = s.of(x.media).map_or(Value::Null, |f| f.evidence.clone());
            o
        })
        .collect();
    Ok(with(info, json!({"items": items, "unmatched": un})).into())
}
/// Clips of a timeline into sync with one of them.
fn align(app: &App, c: &Ctx, a: &Args, p: &ProjectRef) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    ensure!(a.str("mode").is_none_or(|m| ["move", "slip"].contains(&m)), "mode of align is move or slip");
    let slip = a.str("mode") == Some("slip");
    let reference = if a.get("reference").is_some() { a.clip("reference", app, &seq)? } else { clips[0] };
    let clip = |i: Id| seq.clip(i).with_context(|| format!("no clip:{i}"));
    let base = clip(reference)?.clone();
    ensure!(base.kind == ClipKind::Media, "'{}' is not a media clip", base.name);
    // linked partners move along: of each group one is measured, sound before picture
    let mut list: Vec<ClipRef> = vec![];
    for id in &clips {
        let x = clip(*id)?;
        let with_ref = x.id == reference || x.link != 0 && x.link == base.link;
        if x.kind == ClipKind::Media && !with_ref && !list.iter().any(|y| y.link != 0 && y.link == x.link) {
            list.push(x.clone());
        }
    }
    ensure!(!list.is_empty(), "nothing to align with '{}': give other media clips", base.name);
    let runs = |x: &Clip| !(x.remap.len() > 1 || x.freeze || x.reverse || x.speed != 1.0);
    if a.str("method") == Some("marker") && !slip {
        return align_by_marker(app, a, &seq, &base, &list);
    }
    let retimed: Vec<&ClipRef> = list.iter().chain([&base]).filter(|x| !runs(x)).collect();
    ensure!(retimed.is_empty(), "'{}' is retimed: set it to 100 % first", retimed[0].name);
    let mut media = vec![base.media];
    list.iter().for_each(|x| if !media.contains(&x.media) { media.push(x.media) });
    let how = How { reference: Some(base.media), ..How::of(a, None)? };
    let s = place_all(app, c, p, &media, &how)?;
    let r = s.of(base.media).cloned().with_context(|| format!("'{}' cannot be the reference: {}", base.name, s.unmatched.first().map_or("", |u| u.1.as_str())))?;
    let mut moves = vec![];
    let (mut done, mut left) = (vec![], vec![]);
    for x in &list {
        let Some(f) = s.of(x.media) else {
            let why = s.unmatched.iter().find(|u| u.0 == x.media).map_or("", |u| u.1.as_str());
            left.push(json!({"clip": cid(x.id), "name": x.name, "why": why}));
            continue;
        };
        // the timeline time at which the clip's head belongs
        let head = Time::from_secs((f.at - r.at).secs() + x.src_in.secs() / f.speed) - base.src_in + base.start;
        moves.push((x.id, head, f.speed));
        done.push(json!({"clip": cid(x.id), "name": x.name, "by_s": ((head - x.start).secs() * 1e6).round() / 1e6, "confidence": f.confidence, "method": f.method, "evidence": f.evidence}));
    }
    ensure!(!moves.is_empty(), "nothing matches '{}': {}", base.name, left.iter().map(|x| format!("{} ({})", x["name"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    let (_, info) = app.mutate(a, "Align clips", |p| ed::align_clips(p, seq.id, &moves.iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), slip))?;
    Ok(with(info, json!({"reference": cid(reference), "aligned": done, "left": left})).into())
}
/// Clips beside each other by their own markers, whatever their speed: those of a clip and of what is linked with it.
fn align_by_marker(app: &App, a: &Args, seq: &SequenceRef, base: &ClipRef, list: &[ClipRef]) -> Result<Out> {
    let name = a.str("marker");
    let of = |x: &ClipRef| {
        let group = seq.tracks().flat_map(|t| &t.clips).filter(|c| c.id == x.id || x.link != 0 && c.link == x.link);
        one_marker(group.flat_map(|c| c.markers.iter().filter(|k| !k.off).map(move |k| (ed::at(c, k), k.name.clone()))).filter(|k| k.0 >= x.start && k.0 < x.end()).collect(), name)
    };
    let why = |e: String| if e.is_empty() { "it has no marker".to_string() } else { e };
    let (to, _) = of(base).map_err(|e| anyhow!("'{}' cannot be the reference: {}", base.name, why(e)))?;
    let (mut moves, mut done, mut left) = (vec![], vec![], vec![]);
    for x in list {
        match of(x) {
            Ok((t, n)) => {
                // what runs at another speed goes by whole frames: there is no rest to put into its source
                let by = if x.remap.len() > 1 || x.freeze || x.reverse || x.speed != 1.0 { seq.rate.snap(to - t) } else { to - t };
                moves.push((x.id, x.start + by));
                done.push(json!({"clip": cid(x.id), "name": x.name, "by_s": (by.secs() * 1e6).round() / 1e6, "confidence": 1.0, "method": "marker", "evidence": {"marker": n, "at": time_json(seq, t)}}));
            }
            Err(e) => left.push(json!({"clip": cid(x.id), "name": x.name, "why": why(e)})),
        }
    }
    ensure!(!moves.is_empty(), "nothing matches '{}': {}", base.name, left.iter().map(|x| format!("{} ({})", x["name"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    let (_, info) = app.mutate(a, "Align clips", |p| ed::align_clips(p, seq.id, &moves, false))?;
    Ok(with(info, json!({"reference": cid(base.id), "aligned": done, "left": left})).into())
}
