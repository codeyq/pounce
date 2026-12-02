//! Compiles the clips of an audio track into *runs*: maximal stretches of timeline that read one source through one time mapping and one
//! effect chain. Blade cuts (through edits) vanish here, so cutting never disturbs DSP state, and a run is identified by what it reads,
//! not by clip ids, which is what lets voices survive edits.
use crate::fx;
use crate::live::Keyed;
use crate::recorded::{self, Recorded};
use pn_base::{FLICKS, Id, Time, small_ratio};
use pn_model::{ChannelFormat, Clip, ClipKind, Effect, Interp, MediaItem, Project, Track, Transition, schemas, schemas::ca};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FadeCurve {
    Linear,
    EqualPower,
    SCurve,
    Exponential,
    Logarithmic,
}
impl FadeCurve {
    pub fn from_index(i: i32) -> FadeCurve {
        match i {
            0 => FadeCurve::Linear,
            2 => FadeCurve::SCurve,
            3 => FadeCurve::Exponential,
            4 => FadeCurve::Logarithmic,
            _ => FadeCurve::EqualPower,
        }
    }
    /// Rising gain for x in 0..1; the falling side of a crossfade is `gain(1 - x)`.
    pub fn gain(self, x: f64) -> f32 {
        let x = x.clamp(0.0, 1.0);
        (match self {
            FadeCurve::Linear => x,
            FadeCurve::EqualPower => (x * std::f64::consts::FRAC_PI_2).sin(),
            FadeCurve::SCurve => 0.5 - 0.5 * (x * std::f64::consts::PI).cos(),
            FadeCurve::Exponential => (1000f64.powf(x) - 1.0) / 999.0,
            FadeCurve::Logarithmic => (1.0 + 9.0 * x).log10(),
        }) as f32
    }
}
/// A fade between two (fractional) timeline samples.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Ramp {
    pub x0: f64,
    pub x1: f64,
    pub curve: FadeCurve,
}
impl Ramp {
    pub fn rise(&self, n: i64) -> f32 {
        if n as f64 >= self.x1 { 1.0 } else { self.curve.gain((n as f64 - self.x0) / (self.x1 - self.x0).max(1e-9)) }
    }
    pub fn fall(&self, n: i64) -> f32 {
        if n as f64 <= self.x0 { 1.0 } else { self.curve.gain(1.0 - (n as f64 - self.x0) / (self.x1 - self.x0).max(1e-9)) }
    }
}

/// Timeline sample -> source frame.
#[derive(Clone, Debug)]
pub(crate) enum TimeMap {
    /// n + shift: unity speed, bit exact.
    Shift(i64),
    /// c - n: unity speed reversed, bit exact.
    Mirror(i64),
    /// z + n * v
    Linear {
        z: f64,
        v: f64,
    },
    Remap(Arc<Clip>),
}
impl TimeMap {
    /// The map, and how much later than where it reads a sample of it is (see `Identity::rest`). `rest`: of the timeline that the clip is on.
    fn of(c: &Arc<Clip>, rate: u32, rest: f64) -> Option<(TimeMap, f64)> {
        if c.freeze {
            return None;
        }
        if c.remap.len() > 1 {
            // points that were put there and moved nothing: the sound itself
            let off = c.remap[0].src - c.remap[0].t;
            if c.remap.iter().all(|r| r.interp == Interp::Linear && r.src - r.t == off) {
                let z = (off + c.key_origin - c.start).0 as f64 * rate as f64 / FLICKS as f64 + rest;
                let r = round_half_up(z);
                return Some((TimeMap::Shift(r), z - r as f64));
            }
            return Some((TimeMap::Remap(c.clone()), 0.0));
        }
        let v = c.speed.abs();
        if !v.is_finite() || v < 1e-3 {
            return None;
        }
        // src(n) = src_in + (t - start) v, or src_in + span - (t - start) v - one sample when reversed; exact for rational speeds
        let k = rate as i128;
        let (num, den, sgn) = match small_ratio(v) {
            Some((a, b)) => (a as i128, b as i128, true),
            None => (0, 1, false),
        };
        let frames = |flicks_times_den: i128| (flicks_times_den * k) as f64 / (FLICKS as f64 * den as f64);
        if c.reverse {
            let span = c.source_span();
            let z = if sgn {
                frames((c.src_in.0 as i128 + span.0 as i128) * den + c.start.0 as i128 * num)
            } else {
                ((c.src_in + span).0 as f64 + c.start.0 as f64 * v) * rate as f64 / FLICKS as f64
            } - 1.0
                - rest * v;
            if v == 1.0 {
                let r = round_half_up(z);
                return Some((TimeMap::Mirror(r), z - r as f64));
            }
            return Some((TimeMap::Linear { z, v: -v }, 0.0));
        }
        let z = if sgn {
            frames(c.src_in.0 as i128 * den - c.start.0 as i128 * num)
        } else {
            (c.src_in.0 as f64 - c.start.0 as f64 * v) * rate as f64 / FLICKS as f64
        } + rest * v;
        if v == 1.0 {
            let r = round_half_up(z);
            return Some((TimeMap::Shift(r), z - r as f64));
        }
        Some((TimeMap::Linear { z, v }, 0.0))
    }
    /// Source frame at timeline sample n.
    pub fn pos(&self, n: i64, rate: u32) -> f64 {
        match self {
            TimeMap::Shift(s) => (n + s) as f64,
            TimeMap::Mirror(c) => (c - n) as f64,
            TimeMap::Linear { z, v } => z + n as f64 * v,
            TimeMap::Remap(c) => c.source_time(Time::from_scale(n, rate as i64)).0 as f64 * rate as f64 / FLICKS as f64,
        }
    }
    /// Plays towards lower source frames (constant maps; remaps decide per frame).
    pub fn backwards(&self) -> bool {
        match self {
            TimeMap::Shift(_) => false,
            TimeMap::Mirror(_) => true,
            TimeMap::Linear { v, .. } => *v < 0.0,
            TimeMap::Remap(c) => c.remap.last().zip(c.remap.first()).is_some_and(|(b, a)| b.src < a.src),
        }
    }
    pub fn unity(&self) -> bool {
        matches!(self, TimeMap::Shift(_) | TimeMap::Mirror(_))
    }
    /// Largest |speed| of the map.
    pub fn max_speed(&self) -> f64 {
        match self {
            TimeMap::Linear { v, .. } => v.abs(),
            TimeMap::Remap(c) => c
                .remap
                .windows(2)
                .map(|w| {
                    let d = (w[1].t - w[0].t).0.max(1) as f64;
                    // what stands still has no speed, also where it ends with a jump
                    let peak = match w[0].interp {
                        Interp::Hold => return 0.0,
                        Interp::Linear => 1.0,
                        _ => pn_model::curves::steepest(w[0].ease) * 1.05,
                    };
                    (w[1].src - w[0].src).0.abs() as f64 / d * peak
                })
                .fold(1.0, f64::max),
            _ => 1.0,
        }
    }
    pub fn same(&self, o: &TimeMap) -> bool {
        match (self, o) {
            (TimeMap::Shift(a), TimeMap::Shift(b)) | (TimeMap::Mirror(a), TimeMap::Mirror(b)) => a == b,
            (TimeMap::Linear { z, v }, TimeMap::Linear { z: z2, v: v2 }) => v == v2 && (z - z2).abs() < 2e-3,
            (TimeMap::Remap(a), TimeMap::Remap(b)) => a.remap == b.remap && a.start - a.key_origin == b.start - b.key_origin,
            _ => false,
        }
    }
}
/// Where a clip plays its recording.
pub struct Plays(TimeMap, u32);
impl Plays {
    /// None: nothing of it is heard (it stands still).
    pub fn of(c: &Arc<Clip>, rate: u32) -> Option<Plays> {
        TimeMap::of(c, rate, 0.0).map(|m| Plays(m.0, rate))
    }
    /// The frame of it at sample `n` of the timeline.
    pub fn at(&self, n: i64) -> f64 {
        self.0.pos(n, self.1)
    }
    /// Every sample is one of the recording, forwards or backwards.
    pub fn unity(&self) -> bool {
        self.0.unity()
    }
    /// The frames that samples [a, b) of the timeline are made of: from the first on, as many, and whether they are played backwards. None: they stand still,
    /// or go one way and the other.
    pub fn frames(&self, a: i64, b: i64) -> Option<(i64, i64, bool)> {
        if b <= a {
            return None;
        }
        // (an instant before a whole one, where it is played backwards, is that one)
        const NEAR: f64 = 1e-3;
        let (x, y) = (self.at(a), self.at(b));
        if self.unity() {
            let (x, y) = (x as i64, y as i64);
            return Some(if y > x { (x, y - x, false) } else { (y + 1, x - y, true) });
        }
        if x == y {
            return None;
        }
        let back = y < x;
        if matches!(self.0, TimeMap::Remap(_)) {
            let mut last = x;
            for n in a + 1..=b {
                let p = self.at(n);
                if if back { p > last } else { p < last } {
                    return None;
                }
                last = p;
            }
        }
        let (lo, hi) = (x.min(y), x.max(y));
        let first = (lo + NEAR).floor() as i64;
        let end = ((hi - NEAR).ceil() as i64).max(first + 1);
        Some((first, end - first, back))
    }
}
/// (Half a sample that is a sum of fractions is one.)
fn round_half_up(z: f64) -> i64 {
    (z + 0.5 + 1e-6).floor() as i64
}

#[derive(Clone, Debug)]
pub(crate) enum RunSource {
    Media {
        media: Arc<MediaItem>,
        stream: u32,
    },
    /// Nested sequence; `angle` = only that audio track (multicam), and which of what it recorded.
    Nested {
        seq: Id,
        angle: Option<u32>,
        tracks: Recorded,
    },
    /// A sine of a generator: frequency, amplitude.
    Tone {
        hz: f64,
        amp: f64,
    },
}
impl RunSource {
    fn same(&self, o: &RunSource) -> bool {
        match (self, o) {
            (RunSource::Media { media: a, stream: s }, RunSource::Media { media: b, stream: t }) => {
                s == t && (Arc::ptr_eq(a, b) || (a.id == b.id && a.path == b.path && a.offline == b.offline && a.info.stamp() == b.info.stamp()))
            }
            (RunSource::Nested { seq: a, angle: x, tracks: t }, RunSource::Nested { seq: b, angle: y, tracks: u }) => a == b && x == y && t == u,
            (RunSource::Tone { hz: a, amp: x }, RunSource::Tone { hz: b, amp: y }) => a == b && x == y,
            _ => false,
        }
    }
}
/// What a voice is doing, independent of clip ids: equal identity = the same voice may continue.
#[derive(Clone, Debug)]
pub(crate) struct Identity {
    pub source: RunSource,
    pub mode: u8,
    /// See `Clip::channel_order`.
    pub order: Vec<u8>,
    pub format: ChannelFormat,
    /// Of a track that keeps its channels: the pair (from 1) that this is. 0: what its channels are folded to.
    pub pair: u8,
    pub map: TimeMap,
    pub pitch: Keyed,
    pub preserve: bool,
    /// How it is stretched: index of `schemas::STRETCH`.
    pub stretch: u8,
    /// Local time zero in timeline time: anchors stretch grids and key times.
    pub base: Time,
    /// A nested timeline is read at whole samples, which lie this much (in samples) before where they are heard: what it plays in turn is put there,
    /// so that nothing is rounded twice and a sound is where it would be without the timelines around it.
    pub rest: f64,
}
impl Identity {
    /// Same audio at the same time.
    pub fn same(&self, o: &Identity) -> bool {
        self.mode == o.mode
            && self.order == o.order
            && self.format == o.format
            && self.pair == o.pair
            && self.preserve == o.preserve
            && self.stretch == o.stretch
            && self.pitch == o.pitch
            && self.source.same(&o.source)
            && self.map.same(&o.map)
            && (self.rest - o.rest).abs() < 1e-6
            && (self.unity() || self.base == o.base)
    }
    fn unity(&self) -> bool {
        self.map.unity() && !self.pitched()
    }
    pub fn pitched(&self) -> bool {
        self.pitch.animated() || self.pitch.at(Time::ZERO).abs() > 1e-3
    }
}
/// One clip inside a run: its own level automation.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    /// First sample after the member.
    pub end: i64,
    pub base: Time,
    pub gain: Keyed,
    pub pan: Keyed,
}
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub id: Identity,
    /// Audible samples [a, b) including transition handles.
    pub a: i64,
    pub b: i64,
    pub rise: Option<Ramp>,
    pub fall: Option<Ramp>,
    /// Anti-click ramps inside hard edges, in samples.
    pub micro_in: i64,
    pub micro_out: i64,
    pub members: Vec<Member>,
    pub afx: Vec<Effect>,
}
impl Run {
    /// Member that owns sample n (edges extend to the handles).
    pub fn member(&self, n: i64) -> &Member {
        let i = self.members.partition_point(|m| m.end <= n);
        &self.members[i.min(self.members.len() - 1)]
    }
}

fn ceil_sample(t: Time, rate: u32, rest: f64) -> i64 {
    if rest == 0.0 { pn_base::mul_div_ceil(t.0, rate as i64, FLICKS) } else { (samples(t, rate) - rest - 1e-6).ceil() as i64 }
}
fn samples(t: Time, rate: u32) -> f64 {
    t.0 as f64 * rate as f64 / FLICKS as f64
}
fn same_fx(a: &[Effect], b: &[Effect]) -> bool {
    let live = |x: &&Effect| x.enabled && fx::supported(&x.kind);
    a.iter().filter(live).map(|e| (&e.kind, &e.params)).eq(b.iter().filter(live).map(|e| (&e.kind, &e.params)))
}
/// Curve of an audio transition: its `curve` parameter when the schema has one, else inferred from the id, else equal power.
pub fn transition_curve(t: &Transition) -> FadeCurve {
    if let Some(s) = schemas::transition(&t.kind) {
        if let Some(d) = s.defs.iter().find(|d| d.id == "curve" && d.choices.contains(&"equal_power")) {
            let i = t.params.float(s, "curve", Time::ZERO).round().max(0.0) as usize;
            return match d.choices.get(i).copied() {
                Some("linear" | "constant_gain") => FadeCurve::Linear,
                Some("s_curve") => FadeCurve::SCurve,
                Some("exponential") => FadeCurve::Exponential,
                Some("logarithmic") => FadeCurve::Logarithmic,
                _ => FadeCurve::EqualPower,
            };
        }
    }
    if t.kind.contains("linear") || t.kind.contains("constant_gain") {
        FadeCurve::Linear
    } else if t.kind.contains("s_curve") {
        FadeCurve::SCurve
    } else if t.kind.contains("exponential") {
        FadeCurve::Exponential
    } else {
        FadeCurve::EqualPower
    }
}
fn piece(p: &Project, c: &Arc<Clip>, format: ChannelFormat, pair: u8, rate: u32, rest: f64) -> Option<Identity> {
    if !c.enabled || c.dur.0 <= 0 {
        return None;
    }
    let source = match c.kind {
        ClipKind::Media => RunSource::Media { media: p.media_item(c.media)?.clone(), stream: c.stream },
        ClipKind::Compound => RunSource::Nested { seq: p.seq(c.sequence)?.id, angle: None, tracks: Recorded::Own },
        ClipKind::Multicam => RunSource::Nested { seq: p.seq(c.sequence)?.id, angle: Some(c.angle), tracks: Recorded::of(c) },
        ClipKind::Generator => {
            let (hz, db) = schemas::tone_of(&c.generator, &c.gen_params)?;
            RunSource::Tone { hz, amp: 10f64.powf(db / 20.0) }
        }
        _ => return None,
    };
    let (map, rest) = TimeMap::of(c, rate, rest)?;
    let rest = if matches!(source, RunSource::Nested { .. }) { rest } else { 0.0 };
    let mode = match &source {
        RunSource::Media { media, .. } if c.channel_mode == 0 => media.channel_mode,
        _ => c.channel_mode,
    };
    // (timelines and tones are two channels)
    if pair > 1 {
        let channels = match &source {
            RunSource::Media { media, stream } => media.info.audio.get(*stream as usize).map_or(0, |a| a.channels as usize),
            RunSource::Nested { angle: Some(a), tracks: Recorded::All, .. } => p.seq(c.sequence).map_or(0, |q| recorded::channels(p, q, *a)),
            _ => 0,
        };
        if !crate::formats::on_pair(channels, mode, format, pair as usize - 1) {
            return None;
        }
    }
    let order = match &source {
        RunSource::Media { media, .. } if c.channel_order.is_empty() => media.channel_order.clone(),
        RunSource::Media { .. } => c.channel_order.clone(),
        _ => vec![],
    };
    Some(Identity {
        source,
        mode,
        order,
        format,
        pair,
        map,
        pitch: Keyed::new(&schemas::clip_audio().defs[ca::PITCH], &c.audio),
        preserve: c.preserve_pitch,
        stretch: c.audio.i(schemas::clip_audio(), ca::STRETCH, Time::ZERO) as u8,
        base: c.start - c.key_origin,
        rest,
    })
}
/// Frames available in the source, when known.
fn source_len(p: &Project, s: &RunSource, rate: u32) -> Option<f64> {
    match s {
        RunSource::Media { media, stream } => {
            media.info.audio.get(*stream as usize).map(|a| samples(a.start + a.duration, rate)).filter(|d| *d > 0.0)
        }
        RunSource::Nested { seq, .. } => p.seq(*seq).map(|s| samples(s.duration(), rate)),
        RunSource::Tone { .. } => None,
    }
}
/// The cut or fade at this sample needs no anti-click ramp because the source itself begins / ends there.
fn natural(p: &Project, id: &Identity, n: i64, rate: u32) -> bool {
    let x = id.map.pos(n, rate);
    x.abs() < 1.5 || source_len(p, &id.source, rate).is_some_and(|l| (x - l).abs() < 2.5)
}

/// `edge` = anti-click ramp length in seconds; `rest`: see `Identity`.
pub(crate) fn compile(p: &Project, track: &Track, rate: u32, edge: f64, rest: f64) -> Vec<Arc<Run>> {
    compile_pair(p, track, 0, rate, edge, rest)
}
/// The same for one pair of a track that keeps its channels, see `Identity::pair`.
pub(crate) fn compile_pair(p: &Project, track: &Track, pair: u8, rate: u32, edge: f64, rest: f64) -> Vec<Arc<Run>> {
    let which = pair;
    let samples = |t: Time, rate: u32| samples(t, rate) - rest;
    let sch = schemas::clip_audio();
    // the track's delay: everything on it sounds whole samples later or earlier
    let shift = (track.audio.float(schemas::track_audio(), "delay", Time::ZERO) as f64 * 1e-3 * rate as f64).round() as i64;
    let moved: Vec<Arc<Clip>>;
    let clips = if shift == 0 {
        &track.clips
    } else {
        let by = Time::from_scale(shift, rate as i64);
        moved = track.clips.iter().map(|c| Arc::new(Clip { start: c.start + by, ..(**c).clone() })).collect();
        &moved
    };
    let pieces: Vec<Option<Identity>> = clips.iter().map(|c| piece(p, c, track.feed.format, which, rate, rest)).collect();
    let micro = (edge * rate as f64).round() as i64;
    let touching = |i: usize| i > 0 && clips[i - 1].end() == clips[i].start;
    let pair = |i: usize| if touching(i) { pieces[i - 1].as_ref().zip(pieces[i].as_ref()) } else { None };
    let through = |i: usize| pair(i).is_some_and(|(a, b)| a.same(b));
    let head = |i: usize| clips[i].head.as_ref().filter(|t| t.dur.0 > 0 && !t.off);
    let fade_curve = |c: &Clip, idx: usize| FadeCurve::from_index(c.audio.i(sch, idx, c.key_origin));
    let same_curves = |a: &Clip, b: &Clip| {
        let same = |i: usize| fade_curve(a, i) == fade_curve(b, i);
        (b.fade_in.0 <= 0 || same(ca::FADE_IN_CURVE)) && (a.fade_out.0 <= 0 || same(ca::FADE_OUT_CURVE))
    };
    // the same source goes on, and a fade that lies on the cut
    let on = |i: usize| through(i) && head(i).is_none() && pn_model::through::fades_go_on(&clips[i - 1], &clips[i]);
    let merge = |i: usize| {
        on(i)
            && same_fx(&clips[i - 1].afx, &clips[i].afx)
            && same_curves(&clips[i - 1], &clips[i])
    };
    // how long the parts are that are heard as one, up to the cut before clip i and from it on
    let ends = |i: usize| -> Time {
        let mut k = i - 1;
        while k > 0 && merge(k) {
            k -= 1
        }
        clips[i].start - clips[k].start
    };
    let begins = |i: usize| -> Time {
        let mut k = i;
        while k + 1 < clips.len() && merge(k + 1) {
            k += 1
        }
        clips[k].end() - clips[i].start
    };
    // crossfade region at the cut before clip i
    let cross = |i: usize| -> Option<Ramp> {
        pair(i)?;
        let t = head(i)?;
        let al = t.align.clamp(0.0, 1.0) as f64;
        let before = Time((t.dur.0 as f64 * al).round() as i64).min(ends(i));
        let after = (t.dur - before).min(begins(i));
        let curve = if through(i) { FadeCurve::Linear } else { transition_curve(t) };
        Some(Ramp { x0: samples(clips[i].start - before, rate), x1: samples(clips[i].start + after, rate), curve })
    };
    // the same source continues but level structure or effects differ: a tiny equal-gain crossfade using the handle
    let splice = |i: usize| -> Option<Ramp> {
        (on(i) && !merge(i)).then(|| {
            let s = samples(clips[i].start, rate);
            Ramp { x0: s, x1: s + (micro.max(1) * 4) as f64, curve: FadeCurve::Linear }
        })
    };
    let mut out = vec![];
    let mut i = 0;
    while i < clips.len() {
        let Some(id) = pieces[i].clone() else {
            i += 1;
            continue;
        };
        let mut j = i;
        while j + 1 < clips.len() && merge(j + 1) {
            j += 1;
        }
        let (first, last) = (&clips[i], &clips[j]);
        let (mut a, mut b) = (ceil_sample(first.start, rate, rest), ceil_sample(last.end(), rate, rest));
        let (mut rise, mut fall, mut micro_in, mut micro_out) = (None, None, 0, 0);
        let room = ((b - a) / 4).max(0);
        if let Some(r) = cross(i).or_else(|| splice(i)) {
            a = r.x0.ceil() as i64;
            rise = Some(r);
        } else if let Some(t) = head(i) {
            rise = Some(Ramp {
                x0: samples(first.start, rate),
                x1: samples(first.start + t.dur.min(last.end() - first.start), rate),
                curve: transition_curve(t),
            });
        } else if first.fade_in.0 > 0 {
            // (over the whole of the fade, also where a cut fell into it)
            let (from, long) = first.fade_in_run();
            rise = Some(Ramp {
                x0: samples(from, rate),
                x1: samples(from + long, rate),
                curve: fade_curve(first, ca::FADE_IN_CURVE),
            });
            // (what begins on the way up begins as any other clip does)
            if first.fade_in_part.before.0 > 0 && !natural(p, &id, a, rate) {
                micro_in = micro.min(room);
            }
        } else if !natural(p, &id, a, rate) {
            micro_in = micro.min(room);
        }
        let next_touches = j + 1 < clips.len() && touching(j + 1);
        if let Some(r) = (j + 1 < clips.len()).then(|| cross(j + 1).or_else(|| splice(j + 1))).flatten() {
            b = r.x1.ceil() as i64;
            fall = Some(r);
        } else if let Some(t) = last.tail.as_ref().filter(|t| t.dur.0 > 0 && !t.off && !next_touches) {
            fall = Some(Ramp {
                x0: samples(last.end() - t.dur.min(last.end() - first.start), rate),
                x1: samples(last.end(), rate),
                curve: transition_curve(t),
            });
        } else if last.fade_out.0 > 0 {
            let (to, long) = last.fade_out_run();
            fall = Some(Ramp {
                x0: samples(to - long, rate),
                x1: samples(to, rate),
                curve: fade_curve(last, ca::FADE_OUT_CURVE),
            });
            if last.fade_out_part.after.0 > 0 && !natural(p, &id, b, rate) {
                micro_out = micro.min(room);
            }
        } else if !natural(p, &id, b, rate) {
            micro_out = micro.min(room);
        }
        let members = (i..=j)
            .map(|k| {
                let c = &clips[k];
                Member {
                    end: ceil_sample(c.end(), rate, rest),
                    base: c.start - c.key_origin,
                    gain: Keyed::new(&sch.defs[ca::VOLUME], &c.audio),
                    pan: Keyed::new(&sch.defs[ca::PAN], &c.audio),
                }
            })
            .collect();
        if b > a {
            out.push(Arc::new(Run { id, a, b, rise, fall, micro_in, micro_out, members, afx: first.afx.clone() }));
        }
        i = j + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::{MediaInfo, TrackKind};
    const R: u32 = 48000;
    fn proj() -> Project {
        let mut p = Project { next_id: 100, ..Default::default() };
        p.add_media(MediaItem {
            id: 1,
            path: "/a.wav".into(),
            info: MediaInfo {
                audio: vec![pn_model::AudioStream { duration: Time::SECOND * 60, sample_rate: R, channels: 2, ..Default::default() }],
                ..Default::default()
            },
            ..Default::default()
        });
        p
    }
    fn clip(id: Id, start: f64, dur: f64, src: f64) -> Clip {
        Clip { id, media: 1, start: Time::from_secs(start), dur: Time::from_secs(dur), src_in: Time::from_secs(src), ..Default::default() }
    }
    fn track(c: Vec<Clip>) -> Track {
        Track { id: 9, kind: TrackKind::Audio, clips: c.into_iter().map(Arc::new).collect(), ..Default::default() }
    }
    #[test]
    fn blade_cuts_disappear() {
        let p = proj();
        let one = compile(&p, &track(vec![clip(1, 1.0, 4.0, 2.0)]), R, 0.001, 0.0);
        let two = compile(
            &p,
            &track(vec![clip(1, 1.0, 2.0, 2.0), Clip { key_origin: Time::from_secs(2.0), ..clip(2, 3.0, 2.0, 4.0) }]),
            R,
            0.001,
            0.0,
        );
        assert_eq!((one.len(), two.len()), (1, 1));
        assert_eq!((one[0].a, one[0].b), (two[0].a, two[0].b));
        assert!(one[0].id.same(&two[0].id));
        assert_eq!(two[0].members.len(), 2);
        assert_eq!((two[0].micro_in, two[0].micro_out), (48, 48));
        // trimming away the middle makes it two runs with anti-click ramps
        let cut = compile(&p, &track(vec![clip(1, 1.0, 2.0, 2.0), clip(2, 3.0, 2.0, 4.5)]), R, 0.001, 0.0);
        assert_eq!(cut.len(), 2);
        assert_eq!((cut[0].micro_out, cut[1].micro_in), (48, 48));
        // also at NTSC frame boundaries with fractional samples and at other speeds
        for speed in [1.0, 0.5, 1.25, 2.0 / 3.0, 0.973] {
            let rate = pn_base::FrameRate::new(30000, 1001);
            let (s, m, e) = (rate.from_frame(7), rate.from_frame(40), rate.from_frame(101));
            let whole = Clip { start: s, dur: e - s, speed, src_in: Time::from_secs(1.234), ..clip(1, 0.0, 1.0, 0.0) };
            let left = Clip { dur: m - s, ..whole.clone() };
            let right = Clip { id: 2, start: m, dur: e - m, src_in: whole.source_time(m), key_origin: m - s, ..whole.clone() };
            let r = compile(&p, &track(vec![left, right]), R, 0.001, 0.0);
            assert_eq!(r.len(), 1, "speed {speed}");
        }
    }
    #[test]
    fn transitions_use_handles() {
        let p = proj();
        let mut b = clip(2, 3.0, 2.0, 10.0);
        b.head = Some(Transition { kind: "audio_fade".into(), dur: Time::SECOND, align: 0.5, ..Default::default() });
        let r = compile(&p, &track(vec![clip(1, 1.0, 2.0, 2.0), b]), R, 0.001, 0.0);
        assert_eq!((r[0].b, r[1].a), (168000, 120000));
        assert_eq!(r[0].fall, r[1].rise);
        // from nothing: stays inside the clip
        let mut b = clip(2, 3.0, 2.0, 10.0);
        b.head = Some(Transition { kind: "audio_fade".into(), dur: Time::SECOND, align: 0.5, ..Default::default() });
        b.tail = Some(Transition { kind: "audio_fade".into(), dur: Time::SECOND, align: 0.5, ..Default::default() });
        let r = compile(&p, &track(vec![b]), R, 0.001, 0.0);
        assert_eq!((r[0].a, r[0].b), (144000, 240000));
        assert_eq!(r[0].rise.unwrap().x1, 192000.0);
        assert_eq!(r[0].fall.unwrap().x0, 192000.0);
    }
    #[test]
    fn reverse_and_speed_maps() {
        let p = proj();
        let c = Arc::new(Clip { reverse: true, ..clip(1, 1.0, 2.0, 5.0) });
        let m = TimeMap::of(&c, R, 0.0).unwrap().0;
        // first timeline sample plays the last source sample
        assert_eq!(m.pos(48000, R), (7 * 48000 - 1) as f64);
        assert_eq!(m.pos(48000 * 3 - 1, R), (5 * 48000) as f64);
        let c = Arc::new(Clip { speed: 2.0, ..clip(1, 1.0, 2.0, 5.0) });
        let m = TimeMap::of(&c, R, 0.0).unwrap().0;
        assert_eq!(m.pos(48000, R), (5 * 48000) as f64);
        assert_eq!(m.pos(48000 + 10, R), (5 * 48000 + 20) as f64);
        assert!(TimeMap::of(&Arc::new(Clip { freeze: true, ..clip(1, 0., 1., 0.) }), R, 0.0).is_none());
        let _ = p;
    }
    #[test]
    fn curves() {
        for c in [FadeCurve::Linear, FadeCurve::EqualPower, FadeCurve::SCurve, FadeCurve::Exponential, FadeCurve::Logarithmic] {
            assert!(c.gain(0.0).abs() < 1e-6 && (c.gain(1.0) - 1.0).abs() < 1e-6);
            let mut last = -1.0;
            for i in 0..=100 {
                let g = c.gain(i as f64 / 100.0);
                assert!(g > last);
                last = g;
            }
        }
        for i in 0..=10 {
            let x = i as f64 / 10.0;
            let (a, b) = (FadeCurve::EqualPower.gain(x), FadeCurve::EqualPower.gain(1.0 - x));
            assert!((a * a + b * b - 1.0).abs() < 1e-6);
            assert!((FadeCurve::SCurve.gain(x) + FadeCurve::SCurve.gain(1.0 - x) - 1.0).abs() < 1e-6);
        }
    }
}
