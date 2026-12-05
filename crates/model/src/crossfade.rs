//! How a transition of sound is played: how far it reaches before and behind its cut, bounded by the sound that is heard on either side, and whether it goes
//! straight because one sound goes on through it. The mixer plays it so (`pn_audio::plan`), and what is written for other programmes says it so
//! (`pn_interchange`): one function for both. Which clips play one sound on is the mixer's to say (`Identity::same`); `goes_on` and `one` say it of a project
//! where the mixer is not asked, and a test of the mixer holds them to it.
use crate::model::*;
use crate::schemas::{self, ca};
use crate::Interp;
use pn_base::*;

/// A transition of sound as it is heard.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Cross {
    /// How long before the cut it begins, and behind it it ends.
    pub before: Time,
    pub after: Time,
    /// One sound goes on through it: it goes straight (equal gain), whatever its curve says.
    pub straight: bool,
}
/// The transition at the beginning of `clips[i]` that is played over the cut to the clip before (the caller knows that both touch and are heard).
/// `goes_on(k)`: clip k plays on what k - 1 played; `one(k)`: nothing is heard of the cut before clip k.
pub fn cross(clips: &[ClipRef], i: usize, goes_on: &dyn Fn(usize) -> bool, one: &dyn Fn(usize) -> bool) -> Option<Cross> {
    let t = clips.get(i)?.head.as_ref().filter(|t| t.dur.0 > 0 && !t.off)?;
    if i == 0 {
        return None;
    }
    // how long the sound before the cut and behind it is heard as one
    let mut k = i - 1;
    while k > 0 && one(k) {
        k -= 1
    }
    let ends = clips[i].start - clips[k].start;
    let begins = clips[run_end(clips, i, one)].end() - clips[i].start;
    let before = Time((t.dur.0 as f64 * t.align.clamp(0.0, 1.0) as f64).round() as i64).min(ends);
    let after = (t.dur - before).min(begins);
    Some(Cross { before, after, straight: goes_on(i) })
}
/// The last clip that is heard as one with clip `i`.
pub fn run_end(clips: &[ClipRef], i: usize, one: &dyn Fn(usize) -> bool) -> usize {
    let mut k = i;
    while k + 1 < clips.len() && one(k + 1) {
        k += 1
    }
    k
}
/// How long a transition from nothing at the beginning of clip `i` is: within the sound that is heard as one from there on.
pub fn from_nothing(clips: &[ClipRef], i: usize, one: &dyn Fn(usize) -> bool) -> Option<Time> {
    let t = clips.get(i)?.head.as_ref().filter(|t| t.dur.0 > 0 && !t.off)?;
    Some(t.dur.min(clips[run_end(clips, i, one)].end() - clips[i].start))
}
/// How long a transition to nothing at the end of clip `j` is, the last of those heard as one from `i` on.
pub fn to_nothing(clips: &[ClipRef], i: usize, j: usize) -> Option<Time> {
    let t = clips.get(j)?.tail.as_ref().filter(|t| t.dur.0 > 0 && !t.off)?;
    Some(t.dur.min(clips[j].end() - clips[i].start))
}

/// Something of the clip is heard: it is on, has a length, does not stand still and is of something that sounds (`pn_audio::plan::piece`).
pub fn heard(p: &Project, c: &Clip) -> bool {
    let moves = c.remap.len() > 1 || c.speed.is_finite() && c.speed.abs() >= 1e-3;
    let of = match c.kind {
        ClipKind::Media => p.media.contains_key(&c.media),
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).is_some(),
        ClipKind::Generator => schemas::tone_of(&c.generator, &c.gen_params).is_some(),
        _ => false,
    };
    c.enabled && c.dur.0 > 0 && !c.freeze && moves && of
}
/// Where a clip reads its recording, sample by sample (`pn_audio::plan::TimeMap`).
#[derive(Clone, Debug, PartialEq)]
enum Reads {
    Shift(i64),
    Mirror(i64),
    Linear(f64, f64),
    Remap(Vec<RemapPoint>, Time),
}
fn reads(c: &Clip, rate: u32) -> Option<Reads> {
    let up = |z: f64| (z + 0.5 + 1e-6).floor() as i64;
    if c.freeze {
        return None;
    }
    if c.remap.len() > 1 {
        let off = c.remap[0].src - c.remap[0].t;
        if c.remap.iter().all(|r| r.interp == Interp::Linear && r.src - r.t == off) {
            return Some(Reads::Shift(up((off + c.key_origin - c.start).0 as f64 * rate as f64 / FLICKS as f64)));
        }
        return Some(Reads::Remap(c.remap.clone(), c.start - c.key_origin));
    }
    let v = c.speed.abs();
    if !v.is_finite() || v < 1e-3 {
        return None;
    }
    let k = rate as i128;
    let (num, den, exact) = match small_ratio(v) {
        Some((a, b)) => (a as i128, b as i128, true),
        None => (0, 1, false),
    };
    let frames = |x: i128| (x * k) as f64 / (FLICKS as f64 * den as f64);
    if c.reverse {
        let span = c.source_span();
        let z = if exact { frames((c.src_in.0 as i128 + span.0 as i128) * den + c.start.0 as i128 * num) } else { ((c.src_in + span).0 as f64 + c.start.0 as f64 * v) * rate as f64 / FLICKS as f64 } - 1.0;
        return Some(if v == 1.0 { Reads::Mirror(up(z)) } else { Reads::Linear(z, -v) });
    }
    let z = if exact { frames(c.src_in.0 as i128 * den - c.start.0 as i128 * num) } else { (c.src_in.0 as f64 - c.start.0 as f64 * v) * rate as f64 / FLICKS as f64 };
    Some(if v == 1.0 { Reads::Shift(up(z)) } else { Reads::Linear(z, v) })
}
/// Clip `r` plays on, sample for sample, what `l` played: the same recording, the same channels, the same way (`pn_audio::plan::Identity::same`).
pub fn goes_on(p: &Project, l: &Clip, r: &Clip, rate: u32) -> bool {
    if l.end() != r.start || !heard(p, l) || !heard(p, r) {
        return false;
    }
    let s = schemas::clip_audio();
    let media = |c: &Clip| p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
    let mode = |c: &Clip| media(c).filter(|_| c.channel_mode == 0).map_or(c.channel_mode, |m| m.channel_mode);
    let order = |c: &Clip| match media(c) {
        Some(m) if c.channel_order.is_empty() => m.channel_order.clone(),
        Some(_) => c.channel_order.clone(),
        None => vec![],
    };
    let what = |c: &Clip| match c.kind {
        ClipKind::Media => (c.kind, c.media, c.stream, 0, 0),
        ClipKind::Compound => (c.kind, 0, 0, c.sequence, 0),
        ClipKind::Multicam => (c.kind, 0, c.stream, c.sequence, c.angle),
        _ => (c.kind, 0, 0, 0, 0),
    };
    let tone = |c: &Clip| (c.kind == ClipKind::Generator).then(|| schemas::tone_of(&c.generator, &c.gen_params)).flatten().map(|(a, b)| (a.to_bits(), b.to_bits()));
    // (as the mixer keeps it: its keys, or its value within its range)
    let keyed = |c: &Clip, k: usize| {
        let d = &s.defs[k];
        match c.audio.find(d.id).filter(|_| !c.audio.is_off(d.id)) {
            Some(x) if x.keys.as_ref().is_some_and(|k| !k.is_empty()) => (x.keys.as_ref().map(|k| k.to_vec()), Some(x.around), 0f32),
            Some(x) => (None, None, x.v[0].clamp(d.min, d.max)),
            None => (None, None, d.def[0]),
        }
    };
    let pitch = |c: &Clip| keyed(c, ca::PITCH);
    let stretch = |c: &Clip| c.audio.i(s, ca::STRETCH, Time::ZERO);
    let turned = |c: &Clip| [ca::FIELD_YAW, ca::FIELD_PITCH, ca::FIELD_ROLL].map(|k| keyed(c, k));
    let placed = |c: &Clip| c.audio.b(s, ca::FIELD_ON, Time::ZERO);
    let pitched = |c: &Clip| pitch(c).0.is_some() || pitch(c).2.abs() > 1e-3;
    let (a, b) = (reads(l, rate), reads(r, rate));
    let same_map = match (&a, &b) {
        (Some(Reads::Linear(z, v)), Some(Reads::Linear(y, w))) => v == w && (z - y).abs() < 2e-3,
        (Some(x), Some(y)) => x == y,
        _ => false,
    };
    let unity = matches!(a, Some(Reads::Shift(_) | Reads::Mirror(_))) && !pitched(l);
    what(l) == what(r)
        && tone(l) == tone(r)
        && mode(l) == mode(r)
        && order(l) == order(r)
        && l.preserve_pitch == r.preserve_pitch
        && pitch(l) == pitch(r)
        && stretch(l) == stretch(r)
        && turned(l) == turned(r)
        && placed(l) == placed(r)
        && same_map
        && (unity || l.start - l.key_origin == r.start - r.key_origin)
}
/// Nothing is heard of the cut between `l` and `r`: one sound goes on, no transition or fade lies on it, with the same effects and curves of fades
/// (`pn_audio::plan`, `merge`).
pub fn one(p: &Project, l: &Clip, r: &Clip, rate: u32) -> bool {
    let s = schemas::clip_audio();
    let curve = |c: &Clip, k: usize| c.audio.i(s, k, c.key_origin).clamp(0, 4);
    let live = |c: &Clip| c.afx.iter().filter(|e| e.enabled).map(|e| (e.kind.clone(), e.params.clone())).collect::<Vec<_>>();
    goes_on(p, l, r, rate)
        && r.head.as_ref().is_none_or(|t| t.dur.0 <= 0 || t.off)
        && crate::through::fades_go_on(l, r)
        && live(l) == live(r)
        && (r.fade_in.0 <= 0 || curve(l, ca::FADE_IN_CURVE) == curve(r, ca::FADE_IN_CURVE))
        && (l.fade_out.0 <= 0 || curve(l, ca::FADE_OUT_CURVE) == curve(r, ca::FADE_OUT_CURVE))
}
/// The transitions of sound of a track as the mixer plays them where it is not asked: by the clip whose head each is.
pub fn of_track(p: &Project, t: &Track, rate: u32) -> Vec<(Id, Cross)> {
    let c = &t.clips;
    let on = |k: usize| k > 0 && one(p, &c[k - 1], &c[k], rate);
    let through = |k: usize| k > 0 && goes_on(p, &c[k - 1], &c[k], rate);
    (1..c.len())
        .filter(|i| c[i - 1].end() == c[*i].start && heard(p, &c[i - 1]) && heard(p, &c[*i]))
        .filter_map(|i| cross(c, i, &through, &on).map(|x| (c[i].id, x)))
        .collect()
}
