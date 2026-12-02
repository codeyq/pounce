//! The rule of a compound: what the timeline shows and what is heard stays the same. Where that cannot be, it is said what would differ.
//! What lies on one track stays under the settings of that track, and its transitions at the edges stay outside; what lies on several takes
//! the settings of its tracks along.
use super::primitives::{after_cut, before_cut};
use crate::through::{one_source, reach};
use super::transaction::{Ed, Sel, Tr};
use crate::duck;
use crate::mixing::Feed;
use crate::model::*;
use crate::params::{Keyframe, ParamSet};
use crate::schemas::{self, clip_video, cv, track_audio};
use pn_base::*;
use std::collections::{HashMap, HashSet};

/// Sound that a gate, a compressor or an effect still knows of.
const MEMORY: Time = Time(FLICKS);
const DUCK_TAIL: Time = Time(2 * FLICKS);

/// Where the compound clip goes.
#[derive(Clone, Debug)]
pub(super) enum Spot {
    On(usize),
    /// A new track before that index, with the settings of this one.
    New(usize, Box<Track>),
}
/// One half of the compound clip: its picture or its sound.
pub(super) struct Half {
    pub spot: Spot,
    /// The tracks inside have the settings; else the track that the compound clip is on has them.
    pub inside: bool,
    /// Tracks inside are hidden: another track of the timeline is solo.
    pub hidden: bool,
    pub head: Option<Transition>,
    pub tail: Option<Transition>,
    /// Fades of sound sleep under transitions: they go along.
    pub fades: (Time, Time),
    /// The half is this much longer: what goes inside rings on.
    pub rings: Time,
}
#[derive(Default)]
pub(super) struct Whole {
    pub video: Option<Half>,
    pub audio: Option<Half>,
    /// Tracks of sound that are keys of what goes inside and have nothing there.
    pub keys: Vec<usize>,
    /// Transitions that go outside.
    pub heads: HashSet<Id>,
    pub tails: HashSet<Id>,
    /// More of a clip that a transition over an edge shows.
    pub more: Vec<(Id, Time, Time)>,
    /// Transitions that are asleep beside a neighbour and stay so: (clip, its tail).
    pub asleep: Vec<Id>,
    /// What lies inside before the compound clip begins.
    pub lead: Time,
    /// A generator shows the timecode of its timeline.
    pub timecode: bool,
    pub differs: Vec<String>,
}

/// A track of the list is seen, or heard.
pub(super) fn on_air(list: &[TrackRef], t: &Track) -> bool {
    !t.muted && (t.kind == TrackKind::Subtitle || t.solo || !list.iter().any(|t| t.solo))
}
fn active(t: &Option<Transition>) -> Option<&Transition> {
    t.as_ref().filter(|t| !t.off && t.dur.0 > 0)
}
/// What happens in it is drawn by chance, another way for every clip.
fn chance(h: &Transition) -> bool {
    ["light_leak", "film_burn", "glitch", "shake"].contains(&h.kind.as_str())
}
/// What a strip does with a track that it listens to.
fn listening(which: &str) -> &'static str {
    match which {
        duck::GATE_KEY => "has a gate that listens to",
        duck::COMP_KEY => "has a compressor that listens to",
        _ => "ducks under",
    }
}
fn over(a: &Clip, b: &Clip) -> bool {
    a.start < b.end() && b.start < a.end()
}
/// Nothing of the strip changes the sound.
pub(super) fn plain(t: &Track) -> bool {
    same_sound(t, &Track { kind: TrackKind::Audio, ..Default::default() }, Time::ZERO)
}
/// The same, wherever it goes.
fn bare(t: &Track) -> bool {
    same_sound(t, &Track { kind: TrackKind::Audio, feed: Feed { format: Default::default(), ..t.feed.clone() }, ..Default::default() }, Time::ZERO)
}
/// What two tracks do to sound is the same, with what is in the time of `b` moved by `by`. Whether they are heard, and which tracks they listen to,
/// is not looked at.
pub(super) fn same_sound(a: &Track, b: &Track, by: Time) -> bool {
    let quiet = !duck::on(a) && !duck::on(b);
    let sch = track_audio();
    let same = |s: &crate::params::ParamSchema, a: &ParamSet, b: &ParamSet, id: &str| {
        let of = |p: &ParamSet, by: Time| {
            let off = p.is_off(id);
            let later = |k: &[Keyframe]| k.iter().map(|k| Keyframe { t: k.t + by, ..*k }).collect::<Vec<_>>();
            let keys = p.keys(id).filter(|k| !off && !k.is_empty()).map(|k| later(k));
            let axes = p.axes(id).filter(|_| keys.is_some()).map(|a| a.iter().map(|l| later(l)).collect::<Vec<_>>());
            let v = if keys.is_some() { [0.0; 4] } else { p.value(s, id, Time::ZERO) };
            let around = if keys.is_some() { p.around(id) } else { crate::Around::STAY };
            (keys, axes, around, v, off)
        };
        of(a, Time::ZERO) == of(b, by)
    };
    let fx = |t: &'_ Track| t.afx.iter().filter(|f| f.enabled).cloned().collect::<Vec<Effect>>();
    let (x, y) = (fx(a), fx(b));
    (a.feed.format == b.feed.format && a.feed.same_way(&b.feed))
        && sch.defs.iter().filter(|d| !duck::LISTENS.iter().any(|x| x.0 == d.id) && !(quiet && d.id.starts_with("duck_"))).all(|d| same(sch, &a.audio, &b.audio, d.id))
        && x.len() == y.len()
        && x.iter().zip(&y).all(|(x, y)| {
            x.kind == y.kind && schemas::audio_fx(&x.kind).map_or(x.params == y.params, |s| s.defs.iter().all(|d| x.params.text(d.id) == y.params.text(d.id) && same(s, &x.params, &y.params, d.id)))
        })
}
/// What the strip does to one sample does not depend on the others: two of them do the same as one for their sum.
pub(super) fn linear(t: &Track) -> bool {
    let s = track_audio();
    let on = |id: &str| t.audio.keys(id).is_some() && !t.audio.is_off(id) || t.audio.float(s, id, Time::ZERO) > 0.5;
    !t.afx.iter().any(|f| f.enabled) && !["gate_on", "comp_on", "lim_on", "duck_on"].iter().any(|id| on(id))
}
/// What the strip does to a sample is of that moment alone: a fade before it is the same as one behind it.
fn instant(t: &Track) -> bool {
    let s = track_audio();
    linear(t) && !(t.audio.keys("eq_on").is_some() && !t.audio.is_off("eq_on") || t.audio.float(s, "eq_on", Time::ZERO) > 0.5)
}
/// How long the strip is heard after the sound that goes in has ended.
fn rings(t: &Track) -> Time {
    if instant(t) {
        return Time::ZERO;
    }
    let of = |f: &Effect| {
        let s = schemas::audio_fx(&f.kind);
        let v = |id: &str| s.map_or(0.0, |s| f.params.float(s, id, Time::ZERO)) as f64;
        match f.kind.as_str() {
            "reverb" => v("predelay") * 1e-3 + v("decay"),
            "delay" => v("time") * 1e-3 * (0.001f64.ln() / (v("feedback") * 0.01).clamp(0.001, 0.99).ln()).clamp(1.0, 60.0),
            _ => 0.0,
        }
    };
    Time::from_secs(t.afx.iter().filter(|f| f.enabled).map(of).fold(0.25, |a, b| a + b).min(15.0))
}
/// The settings of a track, at times that are `by` later.
pub(super) fn settings(p: &mut Project, t: &Track, by: Time) -> Track {
    let mut n = Track { id: p.new_id(), kind: t.kind, name: t.name.clone(), label: t.label, muted: t.muted, solo: t.solo, style: t.style.clone(), language: t.language.clone(), height: t.height, audio: t.audio.clone(), afx: t.afx.clone(), feed: t.feed.clone(), ..Default::default() };
    for x in &mut n.feed.sends {
        x.id = p.new_id();
        x.params.map_key_times(|t| t + by);
    }
    n.audio.map_key_times(|t| t + by);
    n.style.map_key_times(|t| t + by);
    for f in &mut n.afx {
        f.id = p.new_id();
        f.params.map_key_times(|t| t + by);
    }
    n
}
/// The clip is nothing by itself: it changes what is below it.
pub(super) fn only_on_below(c: &Clip) -> bool {
    changes_below(c).is_some()
}
fn changes_below(c: &Clip) -> Option<&'static str> {
    if c.kind == ClipKind::Adjustment {
        return Some("an adjustment");
    }
    let wraps = |f: &Effect| f.enabled && f.kind == "chroma_key" && schemas::video_fx(&f.kind).is_some_and(|s| f.params.keys("light_wrap").is_some() || f.params.float(s, "light_wrap", Time::ZERO) > 0.0);
    c.fx.iter().any(wraps).then_some("light wrap")
}
/// The clip shows something other than itself laid over what is below: it needs that.
fn works_on_below(c: &Clip) -> Option<&'static str> {
    if let Some(how) = changes_below(c) {
        return Some(how);
    }
    let mode = |v: f32| schemas::BLEND_MODES.get(v as usize).copied().filter(|_| v > 0.0);
    let s = clip_video();
    match c.video.keys("blend").filter(|_| !c.video.is_off("blend")) {
        Some(k) => k.iter().find_map(|k| mode(k.v[0])),
        None => mode(c.video.f(s, cv::BLEND, Time::ZERO)),
    }
}
/// Nothing can be seen through it, as far as can be told from what it is.
fn covers(p: &Project, s: &Sequence, t: &Track, i: usize, sel: &HashSet<Id>) -> bool {
    let c = &t.clips[i];
    // (a picture of another shape than its sequence has nothing around it)
    let one = |m: &&std::sync::Arc<MediaItem>| c.kind == ClipKind::Media && !m.offline && !m.info.meta.contains_key("sequence.shapes");
    let Some(v) = p.media.get(&c.media).filter(one).and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first())) else { return false };
    let inside = |n: Option<&ClipRef>| n.is_some_and(|n| sel.contains(&n.id) && n.enabled);
    let full = [0, 180].contains(&(v.rotation % 360)) && v.width as u64 * s.height as u64 == v.height as u64 * s.width as u64;
    let idle = |g: &Option<std::sync::Arc<Grade>>| g.as_ref().is_none_or(|g| g.nodes.iter().all(|n| n.kind == NodeType::Corrector));
    // as large as it is: what is smaller has a border
    let whole = s.scaling_of(c, c.local_time(c.start)) != 3 && !c.video.animated("fit") || v.width >= s.width && v.height >= s.height;
    full && whole && !v.alpha
        && c.video.iter().all(|v| ["fit", "filter", "fade_curve"].contains(&&*v.id) || c.video.is_off(&v.id))
        && !c.fx.iter().any(|f| f.enabled)
        && c.stabilization.is_none()
        && idle(&c.grade)
        && c.fade_in.0 == 0
        && c.fade_out.0 == 0
        && (active(&c.head).is_none() || inside(t.adjacent_prev(i)))
        && (active(&c.tail).is_none() || t.adjacent_next(i).is_some())
        && t.adjacent_next(i).is_none_or(|n| active(&n.head).is_none() || inside(Some(n)))
}

/// What is selected, and what there is around it.
struct View<'e, 'p> {
    e: &'e Ed<'p>,
    sel: &'e [Sel],
    ids: HashSet<Id>,
    a: Time,
    b: Time,
    out: Whole,
}
impl View<'_, '_> {
    fn c(&self, s: &Sel) -> &Clip {
        self.e.c(s.tr, s.i)
    }
    fn of(&self, k: TrackKind) -> impl Iterator<Item = &Sel> {
        self.sel.iter().filter(move |s| s.tr.0 == k)
    }
    fn air(&self, tr: Tr) -> bool {
        on_air(self.e.s.list(tr.0), self.e.t(tr))
    }
    /// Seen, or heard.
    fn shown(&self, s: &Sel) -> bool {
        self.c(s).enabled && self.air(s.tr)
    }
    fn tracks(&self, k: TrackKind) -> Vec<usize> {
        let mut v: Vec<usize> = self.of(k).map(|s| s.tr.1).collect();
        v.sort();
        v.dedup();
        v
    }
    fn name(&self, tr: Tr, c: &Clip) -> String {
        format!("clip:{} on {}", c.id, self.e.label(tr))
    }
    fn outside(&self, tr: Tr) -> impl Iterator<Item = &ClipRef> {
        self.e.t(tr).clips.iter().filter(|c| !self.ids.contains(&c.id))
    }
    fn differs(&mut self, what: String) {
        if !self.out.differs.contains(&what) {
            self.out.differs.push(what)
        }
    }
    /// The compound clip can lie there, and nothing beside it would become (or stop being) its neighbour in a transition.
    fn takes(&self, tr: Tr, rings: Time) -> bool {
        let t = self.e.t(tr);
        let (a, b) = (self.a, self.b + rings);
        let mine = |c: Option<&ClipRef>| c.is_some_and(|c| self.ids.contains(&c.id));
        !t.locked
            && self.outside(tr).all(|c| c.end() <= a || c.start >= b)
            && t.clips.iter().enumerate().filter(|(_, c)| !self.ids.contains(&c.id)).all(|(i, c)| {
                (c.start != b || active(&c.head).is_none() || mine(t.adjacent_prev(i))) && (c.end() != a || active(&c.tail).is_none() || t.adjacent_next(i).is_some())
            })
    }
    /// A transition with something that stays outside.
    fn crosses(&self, tr: Tr) -> bool {
        let t = self.e.t(tr);
        let mine = |c: &ClipRef| self.ids.contains(&c.id);
        (1..t.clips.len()).any(|i| t.adjacent_prev(i).is_some_and(|p| mine(p) != mine(&t.clips[i])) && active(&t.clips[i].head).is_some())
    }
    fn first(&self, list: &[usize], k: TrackKind, rings: Time, ok: impl Fn(&Track, usize) -> bool) -> Option<usize> {
        let good: Vec<usize> = list.iter().copied().filter(|i| self.takes(Tr(k, *i), rings) && ok(self.e.t(Tr(k, *i)), *i)).collect();
        good.iter().copied().find(|i| self.crosses(Tr(k, *i))).or(good.first().copied())
    }
    fn plate(&self, k: TrackKind, muted: bool, solo: bool) -> Box<Track> {
        Box::new(Track { kind: k, muted, solo, ..Default::default() })
    }
    /// Everything that is seen of one selected clip alone in [a, b).
    fn alone(&self, x: &Sel, a: Time, b: Time) -> bool {
        let sound = x.tr.0 == TrackKind::Audio;
        self.sel.iter().filter(|s| (s.tr.0 == TrackKind::Audio) == sound && s.id != x.id && self.shown(s)).all(|s| self.c(s).end() <= a || self.c(s).start >= b)
    }

    // ------------------------------------------------------------- picture
    fn picture(&mut self) {
        let n = self.e.s.video.len();
        let z = |tr: Tr| if tr.0 == TrackKind::Subtitle { n + tr.1 } else { tr.1 };
        let tracks = self.tracks(TrackKind::Video);
        let subs = self.of(TrackKind::Subtitle).next().is_some();
        if tracks.is_empty() && !subs {
            return;
        }
        // what stays outside has to lie over or under all of it
        let (mut lo, mut hi, mut under, mut above) = (0, n, None, None);
        let mine: Vec<(usize, Clip)> = self.sel.iter().filter(|s| s.tr.0 != TrackKind::Audio && self.shown(s)).map(|s| (z(s.tr), self.c(s).clone())).collect();
        let all: Vec<Tr> = self.e.all().into_iter().filter(|tr| tr.0 != TrackKind::Audio && self.air(*tr)).collect();
        for tr in &all {
            for c in self.outside(*tr).filter(|c| c.enabled && c.start < self.b && c.end() > self.a) {
                let k = z(*tr);
                if k + 1 > lo && mine.iter().any(|(m, x)| *m > k && over(x, c)) {
                    (lo, under) = (k + 1, Some(self.name(*tr, c)))
                }
                if k < hi && mine.iter().any(|(m, x)| *m < k && over(x, c)) {
                    (hi, above) = (k, Some(self.name(*tr, c)))
                }
            }
        }
        if lo > hi {
            let w = match (&under, &above) {
                (Some(u), Some(o)) if u != o => format!("{u} lies under a part of it and {o} over another, and both stay outside"),
                (Some(u), None) => format!("{u} lies over the pictures and under the subtitles of it, and stays outside"),
                (Some(u), _) | (_, Some(u)) => format!("{u} lies between its clips and stays outside"),
                _ => String::new(),
            };
            self.differs(w)
        }
        let (lo, hi) = if lo > hi { (0, n) } else { (lo, hi) };
        let list = &self.e.s.video;
        let solo = list.iter().any(|t| t.solo);
        let of = |i: usize| &list[i];
        let like = tracks.first().map(|i| of(*i));
        let alike = like.is_some_and(|l| tracks.iter().all(|i| (of(*i).muted, of(*i).solo) == (l.muted, l.solo)));
        let outside = alike && (!subs || tracks.iter().all(|i| on_air(list, of(*i))));
        let chosen = tracks.iter().any(|i| of(*i).solo);
        let hidden = !outside && solo && !chosen && subs;
        let want = solo && (chosen || subs);
        let top: Vec<usize> = if tracks.is_empty() { n.checked_sub(1).into_iter().collect() } else { tracks.clone() };
        let found = self.first(&top, TrackKind::Video, Time::ZERO, |t, i| {
            i >= lo && i < hi && if outside { like.is_some_and(|l| (l.muted, l.solo) == (t.muted, t.solo)) } else { !t.muted && (!solo || t.solo == want) }
        });
        let spot = found.map_or_else(
            || {
                let at = tracks.first().map_or(n, |i| i + 1).clamp(lo, hi);
                let (muted, s) = if outside { like.map_or((false, false), |l| (l.muted, l.solo)) } else { (false, want) };
                Spot::New(at, self.plate(TrackKind::Video, muted, s))
            },
            Spot::On,
        );
        // the effects of a track work on what it shows, and that stays so where nothing leaves it and nothing else comes to it
        let stays = |i: usize| matches!(spot, Spot::On(at) if at == i) && tracks.len() == 1 && !subs;
        let with: Vec<usize> = tracks.iter().copied().filter(|i| on_air(list, of(*i)) && of(*i).fx.iter().any(|f| f.enabled) && !stays(*i)).collect();
        let with: Vec<String> = with.into_iter().map(|i| self.e.label(Tr(TrackKind::Video, i))).collect();
        for label in with {
            self.differs(format!("the effects of {label} work on what is on that track alone"))
        }
        self.below();
        let timecode = self.of(TrackKind::Video).any(|s| self.c(s).kind == ClipKind::Generator && self.c(s).generator == "timecode");
        self.out.timecode = timecode;
        self.out.video = Some(Half { spot, inside: !outside, hidden, head: None, tail: None, fades: Default::default(), rings: Time::ZERO });
    }
    /// Blend modes and adjustments work on what is inside alone.
    fn below(&mut self) {
        let list: Vec<Sel> = self.of(TrackKind::Video).filter(|s| self.shown(s)).copied().collect();
        for s in &list {
            let c = self.c(s).clone();
            let Some(how) = works_on_below(&c) else { continue };
            let what = format!("{} ({how})", self.name(s.tr, &c));
            let lower = (0..s.tr.1).map(|i| Tr(TrackKind::Video, i)).filter(|tr| self.air(*tr));
            let out = lower.into_iter().find_map(|tr| self.outside(tr).find(|u| u.enabled && over(u, &c)).map(|u| self.name(tr, u)));
            if let Some(u) = out {
                self.differs(format!("{what} works on {u}, which stays outside"));
                continue;
            }
            // laid over black these are the same as laid over nothing
            if ["add", "screen", "exclusion"].contains(&how) && !c.video.animated("blend") {
                continue;
            }
            let mut open = vec![(c.start, c.end())];
            for x in list.iter().filter(|x| x.tr.1 < s.tr.1 && covers(self.e.p, &self.e.s, self.e.t(x.tr), x.i, &self.ids)) {
                let x = self.c(x);
                open = open.into_iter().flat_map(|(a, b)| [(a, b.min(x.start)), (a.max(x.end()), b)]).filter(|(a, b)| a < b).collect();
            }
            if !open.is_empty() {
                self.differs(format!("{what} works on what is behind the pictures, and inside there is nothing"));
            }
        }
    }

    // ------------------------------------------------------------- sound
    fn sound(&mut self) {
        let tracks = self.tracks(TrackKind::Audio);
        let Some(first) = tracks.first() else { return };
        let list = self.e.s.audio.clone();
        let solo = list.iter().any(|t| t.solo);
        let like = list[*first].clone();
        // (with buses, sends and groups: whether it all goes the same way)
        let way = tracks.iter().all(|i| list[*i].feed.same_way(&like.feed));
        let alike = way && tracks.iter().all(|i| bare(&list[*i]) && (list[*i].muted, list[*i].solo) == (like.muted, like.solo));
        let outside = tracks.len() == 1 || alike;
        let want = solo && tracks.iter().any(|i| list[*i].solo);
        let ears = duck::ears(like.id, &like.audio);
        let as_like = |t: &Track| (t.muted, t.solo) == (like.muted, like.solo) && same_sound(t, &like, Time::ZERO) && duck::ears(t.id, &t.audio) == ears;
        if !outside && !way {
            self.differs("the tracks of its sound go different ways (buses, sends or groups), and it goes one".into())
        }
        if !outside && tracks.iter().any(|i| list[*i].feed.early()) {
            self.differs("a send takes the sound of a track before its fader, which goes inside".into())
        }
        let goes = |t: &Track| if way { t.feed.same_way(&like.feed) } else { t.feed.straight() };
        let ok = |t: &Track| if outside { as_like(t) } else { bare(t) && goes(t) && !t.muted && (!solo || t.solo == want) };
        let rest: Vec<usize> = if outside { (0..list.len()).filter(|i| !tracks.contains(i)).collect() } else { vec![] };
        let rings = if outside { Time::ZERO } else { self.rings(&tracks) };
        let found = self.first(&tracks, TrackKind::Audio, rings, |t, _| ok(t)).or_else(|| self.first(&rest, TrackKind::Audio, rings, |t, _| ok(t)));
        let spot = found.map_or_else(
            || {
                let t = if outside { Box::new(Track { id: 0, name: String::new(), clips: vec![], locked: false, ..Track::clone(&like) }) } else {
                    let feed = if way { Feed { format: Default::default(), ..like.feed.clone() } } else { Feed::default() };
                    Box::new(Track { feed, ..*self.plate(TrackKind::Audio, false, want) })
                };
                Spot::New(tracks.last().unwrap() + 1, t)
            },
            Spot::On,
        );
        let at = if let Spot::On(i) = spot { Some(i) } else { None };
        self.ducking(&tracks, at, !outside);
        self.memory(&tracks, at, !outside);
        self.out.audio = Some(Half { spot, inside: !outside, hidden: false, head: None, tail: None, fades: Default::default(), rings });
    }
    /// How long what goes inside is heard after its end: not after the end of the timeline.
    fn rings(&self, tracks: &[usize]) -> Time {
        let of = |i: &usize| {
            let tr = Tr(TrackKind::Audio, *i);
            let end = self.of(TrackKind::Audio).filter(|x| x.tr == tr && self.shown(x)).map(|x| self.c(x).end()).max();
            end.map_or(Time::ZERO, |end| end + rings(self.e.t(tr)) - self.b)
        };
        let most = tracks.iter().map(of).max().unwrap_or_default().min(self.e.s.duration() - self.b).max(Time::ZERO);
        self.e.s.rate.from_frame(self.e.s.rate.to_frame(most + self.e.fd() - Time(1)))
    }
    /// What ducks under what goes inside, and the other way round.
    fn ducking(&mut self, tracks: &[usize], at: Option<usize>, inside: bool) {
        let s = &self.e.s;
        let heard = |i: usize| on_air(&s.audio, &s.audio[i]);
        let label = |i: usize| self.e.label(Tr(TrackKind::Audio, i));
        let near = |c: &ClipRef| c.enabled && c.start < self.b + DUCK_TAIL && c.end() > self.a - DUCK_TAIL;
        let mut said = vec![];
        let mut keys = vec![];
        let listen = s.audio.iter().enumerate().filter(|(i, _)| heard(*i)).flat_map(|(i, t)| duck::ears(t.id, &t.audio).into_iter().map(move |e| (i, e)));
        for (i, (which, of)) in listen {
            let Some(k) = s.audio.iter().position(|x| x.id == of) else { continue };
            let what = listening(which);
            let key = self.outside(Tr(TrackKind::Audio, k)).find(|c| near(c));
            let mine = tracks.contains(&i);
            if mine && inside {
                match key {
                    Some(c) => said.push(format!("{} {what} {}, where clip:{} stays outside", label(i), label(k), c.id)),
                    None if !tracks.contains(&k) => keys.push(k),
                    None => {}
                }
            }
            // what stays outside listens to a track that the sound leaves
            let stays = self.outside(Tr(TrackKind::Audio, i)).any(near) || mine && !inside;
            let leaves = tracks.contains(&k) && (inside || at != Some(k));
            let speaks = self.of(TrackKind::Audio).any(|x| x.tr.1 == k && self.c(x).enabled);
            if stays && leaves && speaks && !s.audio[k].muted {
                said.push(format!("{} {what} {}, whose sound goes inside", label(i), label(k)))
            }
        }
        // a bus listens too
        for (b, (which, of)) in s.buses.iter().flat_map(|b| duck::ears(b.id, &b.audio).into_iter().map(move |e| (b, e))) {
            let Some(k) = s.audio.iter().position(|x| x.id == of) else { continue };
            let speaks = self.of(TrackKind::Audio).any(|x| x.tr.1 == k && self.c(x).enabled);
            if tracks.contains(&k) && (inside || at != Some(k)) && speaks && !s.audio[k].muted {
                said.push(format!("{} {} {}, whose sound goes inside", s.bus_label(b.id), listening(which), label(k)))
            }
        }
        keys.dedup();
        self.out.keys = keys;
        said.into_iter().for_each(|w| self.differs(w));
    }
    /// Strips that remember what is not there any more.
    fn memory(&mut self, tracks: &[usize], at: Option<usize>, inside: bool) {
        for i in tracks {
            let tr = Tr(TrackKind::Audio, *i);
            let t = self.e.t(tr).clone();
            if !self.air(tr) || linear(&t) || !inside && at == Some(*i) {
                continue;
            }
            let label = self.e.label(tr);
            let near = |c: &ClipRef| c.enabled && self.of(TrackKind::Audio).filter(|x| x.tr == tr && self.c(x).enabled).any(|x| c.start < self.c(x).end() + MEMORY && c.end() > self.c(x).start - MEMORY);
            let beside = self.outside(tr).find(|c| near(c)).map(|c| c.id);
            if let Some(c) = beside {
                self.differs(format!("clip:{c} stays outside, on {label}, whose gate, dynamics or effects work on it and on what goes inside as one"))
            }
        }
    }

    // ------------------------------------------------------------- transitions at the edges
    /// Subtitles go inside with their transitions; those that they share with one that stays outside cannot.
    fn captions(&mut self) {
        for s in self.of(TrackKind::Subtitle).copied().collect::<Vec<_>>() {
            let (t, c) = (self.e.t(s.tr), self.c(&s));
            let out = |x: Option<&ClipRef>| x.filter(|x| !self.ids.contains(&x.id)).cloned();
            let (prev, next) = (out(t.adjacent_prev(s.i)), out(t.adjacent_next(s.i)));
            let shown = self.shown(&s);
            let pair = |u: &Clip, n: &Clip| format!("the transition between clip:{} and clip:{} is cut off: one of them stays outside", u.id, n.id);
            let mut said = vec![];
            said.extend(prev.as_ref().filter(|_| shown && active(&c.head).is_some()).map(|u| pair(u, c)));
            said.extend(next.as_ref().filter(|n| shown && active(&n.head).is_some()).map(|n| pair(c, n)));
            // (a tail beside a neighbour sleeps, and goes on sleeping without it)
            let asleep = [prev.filter(|u| u.tail.is_some()).map(|u| u.id), next.filter(|_| c.tail.is_some()).map(|_| c.id)];
            self.out.asleep.extend(asleep.into_iter().flatten());
            said.into_iter().for_each(|w| self.differs(w))
        }
    }
    fn edges(&mut self, kind: TrackKind) {
        let half = match kind {
            TrackKind::Audio => self.out.audio.take(),
            _ => self.out.video.take(),
        };
        let Some(mut half) = half else { return };
        let sound = kind == TrackKind::Audio;
        let (a, b) = (self.a, self.b);
        let at = if let Spot::On(i) = half.spot { Some(i) } else { None };
        let free = |at: Option<usize>, t: Time, head: bool| at.is_none_or(|i| self.outside(Tr(kind, i)).all(|c| if head { c.end() != t } else { c.start != t }));
        let (clear_head, clear_tail) = (free(at, a, true), free(at, b, false) && half.rings.0 == 0);
        for s in self.of(kind).copied().collect::<Vec<_>>() {
            let t = self.e.t(s.tr).clone();
            let c = t.clips[s.i].clone();
            let here = at == Some(s.tr.1);
            // a fade before the dynamics is not one behind them
            let moves = !sound || !half.inside || instant(&t);
            let stays = |x: Option<&ClipRef>| x.filter(|x| !self.ids.contains(&x.id)).cloned();
            let (prev, next) = (stays(t.adjacent_prev(s.i)), stays(t.adjacent_next(s.i)));
            // ---- its head
            let first = here && c.start == a;
            match (&c.head, &prev) {
                (Some(h), Some(u)) => {
                    let pair = format!("the transition between clip:{} and clip:{}", u.id, c.id);
                    let w = if h.off || h.dur.0 <= 0 {
                        (!first).then(String::new)
                    } else {
                        let early = before_cut(h).min(u.dur);
                        self.why_not(&s, &c, h, first, moves, early, (a, a + after_cut(h)), true).map(|w| format!("{pair} {w}"))
                    };
                    match w {
                        None => {
                            half.head = Some(h.clone());
                            half.fades.0 = if sound && active(&c.head).is_some() { c.fade_in } else { Time::ZERO };
                            self.out.heads.insert(c.id);
                        }
                        Some(w) if !w.is_empty() => self.differs(w),
                        Some(_) => {}
                    }
                }
                (Some(h), None) if moves && self.shown(&s) && !chance(h) && c.start == a && clear_head && half.head.is_none() && t.adjacent_prev(s.i).is_none() => {
                    if self.alone(&s, a, a + h.dur) {
                        half.head = Some(h.clone());
                        half.fades.0 = if sound && active(&c.head).is_some() { c.fade_in } else { Time::ZERO };
                        self.out.heads.insert(c.id);
                    }
                }
                _ => {}
            }
            if let Some(u) = prev.filter(|u| u.tail.is_some() && !first) {
                self.out.asleep.push(u.id)
            }
            // ---- its tail
            let last = here && c.end() == b && half.rings.0 == 0;
            if let Some(n) = &next {
                if let Some(h) = active(&n.head) {
                    let late = after_cut(h).min(n.dur);
                    match self.why_not(&s, &c, h, last, moves, late, (b - before_cut(h), b), false) {
                        Some(w) => self.differs(format!("the transition between clip:{} and clip:{} {w}", c.id, n.id)),
                        None if sound => {
                            half.fades.1 = c.fade_out;
                            self.out.tails.insert(c.id);
                        }
                        None => {}
                    }
                }
                if let Some(x) = &c.tail {
                    if last {
                        half.tail = Some(x.clone());
                        self.out.tails.insert(c.id);
                    } else {
                        self.out.asleep.push(c.id)
                    }
                }
            } else if let Some(x) = c.tail.as_ref().filter(|x| moves && self.shown(&s) && !chance(x) && c.end() == b && clear_tail && half.tail.is_none() && t.adjacent_next(s.i).is_none() && self.alone(&s, b - x.dur, b)) {
                half.tail = Some(x.clone());
                half.fades.1 = if sound && active(&c.tail).is_some() { c.fade_out } else { Time::ZERO };
                self.out.tails.insert(c.id);
            }
        }
        match kind {
            TrackKind::Audio => self.out.audio = Some(half),
            _ => self.out.video = Some(half),
        }
    }
    /// Why a transition over an edge cannot stay there; what it shows of the clip beyond its edge (`reach`) goes inside.
    #[allow(clippy::too_many_arguments)]
    fn why_not(&mut self, s: &Sel, c: &Clip, h: &Transition, at_edge: bool, moves: bool, reach: Time, part: (Time, Time), head: bool) -> Option<String> {
        if !at_edge {
            return Some("is cut off: the compound clip does not lie and end where that clip did".into());
        }
        if !moves {
            return Some(format!("is heard before the equaliser, dynamics or effects of {}, and would be behind them", self.e.label(s.tr)));
        }
        if !self.alone(s, part.0, part.1) {
            return Some("is of that clip alone, and would be of all that is inside".into());
        }
        // (of what it goes to, or from when that shows nothing)
        let next = self.e.t(s.tr).adjacent_next(s.i);
        if chance(h) && s.tr.0 == TrackKind::Video && (head || next.is_some_and(|n| !n.enabled)) {
            return Some(format!("({}) is another one for every clip", h.kind));
        }
        if reach.0 <= 0 {
            return None;
        }
        // (a fade of sound sleeps under a transition)
        if s.tr.0 == TrackKind::Video && if head { c.fade_in.0 > 0 } else { c.fade_out.0 > 0 } {
            return Some("lies over a fade of that clip".into());
        }
        let p = &c.gen_params;
        let g = schemas::title();
        let set = |id: &str| p.keys(id).is_some() || p.float(g, id, Time::ZERO) > 0.0;
        if c.kind == ClipKind::Title && (set("roll") || set(if head { "anim_in" } else { "anim_out" })) || c.kind == ClipKind::Generator && c.generator == "countdown" && !head {
            return Some("lies over an animation of that clip".into());
        }
        let video = s.tr.0 == TrackKind::Video;
        let room = self.e.src(s.tr, c).room(c, Time::ZERO);
        let room = if head { room.0 } else { room.1 };
        let fd = self.e.fd();
        let whole = |t: Time| if video { self.e.s.rate.from_frame(self.e.s.rate.to_frame(t + fd - Time(1))) } else { t };
        let d = whole(reach).min(if video && room < Time::MAX { self.e.s.rate.snap_down(room) } else { room });
        if d.0 > 0 {
            self.out.more.push(if head { (c.id, d, Time::ZERO) } else { (c.id, Time::ZERO, d) })
        }
        None
    }
}
/// A transition reaches over the parts that a cut divided a clip into: it has to have them all. Those that have not, of these clips.
pub(super) fn parts(s: &Sequence, clips: &[Id]) -> Vec<String> {
    let mine = |c: &Clip| clips.contains(&c.id);
    let mut out = vec![];
    for t in s.tracks().filter(|t| on_air(s.list(t.kind), t)) {
        for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| mine(c) && c.enabled) {
            let cut = |k: usize| k > 0 && k < t.clips.len() && mine(&t.clips[k - 1]) != mine(&t.clips[k]) && one_source(&t.clips[k - 1], &t.clips[k]);
            let edges = [cut(i).then_some(c.start), cut(i + 1).then_some(c.end())];
            if edges == [None; 2] {
                continue;
            }
            let (head, tail) = reach(t, i);
            if edges.iter().flatten().any(|p| head.is_some_and(|x| x > *p) || tail.is_some_and(|x| x < *p)) {
                out.push(format!("a transition goes on in another part of clip:{} on {}, which stays outside", c.id, s.track_label(t.id)))
            }
        }
    }
    out
}
/// What has to be done so that it stays the same, and what cannot.
pub(super) fn plan(e: &Ed, sel: &[Sel], a: Time, b: Time) -> Whole {
    let mut v = View { e, sel, ids: sel.iter().map(|s| s.id).collect(), a, b, out: Whole::default() };
    v.picture();
    v.sound();
    v.edges(TrackKind::Video);
    v.edges(TrackKind::Audio);
    v.captions();
    let mut w = v.out;
    w.differs.extend(parts(&e.s, &sel.iter().map(|s| s.id).collect::<Vec<_>>()));
    let up = |t: Time| e.s.rate.from_frame(e.s.rate.to_frame(t + e.fd() - Time(1)));
    w.lead = w.more.iter().map(|m| up(m.1)).max().unwrap_or_default().min(a);
    // a picture that is held at its first frame is held there only where nothing of another kind lies before it
    let of = |id: Id| sel.iter().find(|s| s.id == id);
    for (id, h, t) in &w.more {
        let Some(s) = of(*id).filter(|s| s.tr.0 == TrackKind::Video) else { continue };
        let c = e.c(s.tr, s.i);
        let wanted = |d: Time, full: Time| d < full;
        let late = w.more.iter().map(|m| m.2).max().unwrap_or_default();
        let held = h.0 > 0 && *h < w.lead && wanted(*h, c.head.as_ref().map_or(Time::ZERO, before_cut)) || t.0 > 0 && *t < late;
        if held {
            w.differs.push(format!("clip:{id} is held at the end of its media in a transition at the edge"));
        }
    }
    w
}

// ------------------------------------------------------------------ and back
/// The clips of a compound clip that was taken away from `tr` go where they are seen and heard as before: on tracks of these settings that are free,
/// else on new ones. Its transitions are theirs again.
pub(super) fn unfold(e: &mut Ed, tr: Tr, c: &Clip, inner: &Sequence, clips: Vec<(Tr, Clip)>) -> Result<()> {
    let mut rows: Vec<(Tr, Vec<Clip>)> = vec![];
    for (k, x) in clips {
        match rows.iter_mut().find(|r| r.0 == k) {
            Some(r) => r.1.push(x),
            None => rows.push((k, vec![x])),
        }
    }
    let was = e.t(tr).id;
    let edges = Edges::of(e, tr, c);
    let placed = match tr.0 {
        TrackKind::Audio => sounds(e, tr, c, inner, rows)?,
        _ => pictures(e, tr, c, inner, rows)?,
    };
    edges.give(e, was, c, &placed)
}
fn lost(c: &Clip, what: impl std::fmt::Display) -> AnyError {
    anyhow!("'{}' has {what}, which would be lost: reset that first", c.name)
}
fn put_all(e: &mut Ed, tr: Tr, v: Vec<Clip>, out: &mut Vec<Id>) {
    for c in v {
        out.push(e.put(tr, c));
    }
}
/// A new track with these settings.
fn add(e: &mut Ed, kind: TrackKind, at: usize, n: Track) -> Result<Tr> {
    let tr = e.new_track(kind, Some(at), "")?;
    let t = e.tm(tr);
    (t.name, t.label, t.muted, t.solo, t.height, t.audio, t.afx) = (n.name, n.label, n.muted, n.solo, n.height, n.audio, n.afx);
    (t.style, t.language, t.feed) = (n.style, n.language, n.feed);
    Ok(tr)
}
fn pictures(e: &mut Ed, tr: Tr, c: &Clip, inner: &Sequence, rows: Vec<(Tr, Vec<Clip>)>) -> Result<Vec<Id>> {
    let by = c.start - c.src_in;
    let (start, end) = (c.start, c.end());
    let here = e.t(tr).clone();
    let seen = on_air(&e.s.video, &here);
    let (rows, subs): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.0.0 == TrackKind::Video);
    let mut out = vec![];
    // subtitles come to lie over everything
    let shown: Vec<&Clip> = subs.iter().filter(|r| seen && !inner.subs[r.0.1].muted).flat_map(|r| &r.1).filter(|x| x.enabled).collect();
    for i in tr.1 + 1..e.s.video.len() {
        let t = &e.s.video[i];
        if let Some(x) = t.clips.iter().find(|x| on_air(&e.s.video, t) && x.enabled && shown.iter().any(|s| over(s, x))) {
            return Err(lost(c, format!("subtitles under clip:{} on V{}", x.id, i + 1)));
        }
    }
    let want = |k: usize| seen && on_air(&inner.video, &inner.video[k]);
    let depth = rows.iter().map(|r| r.0.1 + 1).max().unwrap_or(0);
    let used: HashMap<usize, bool> = rows.iter().map(|r| (r.0.1, want(r.0.1))).collect();
    let n = e.s.video.len();
    let fits = |e: &Ed, base: usize| {
        (0..depth).all(|k| {
            let i = base + k;
            i >= n || !e.t(Tr(TrackKind::Video, i)).locked && e.is_free(Tr(TrackKind::Video, i), start, end) && used.get(&k).is_none_or(|w| on_air(&e.s.video, &e.s.video[i]) == *w)
        })
    };
    // the tracks around this one when they are free and shown (or hidden) as those inside, else new ones: the stacking order stays
    let base = (0..depth).filter_map(|o| tr.1.checked_sub(o)).find(|b| fits(e, *b));
    let mut at = tr.1;
    let mut first = true;
    for (k, v) in rows {
        let w = used[&k.1];
        let t = &inner.video[k.1];
        let plate = Track { name: t.name.clone(), label: t.label, height: t.height, muted: !w, solo: w && here.solo, ..Default::default() };
        let to = match base {
            Some(b) => {
                while e.s.video.len() <= b + k.1 {
                    let hidden = e.s.video.len() == b + k.1 && !w;
                    add(e, TrackKind::Video, e.s.video.len(), Track { muted: hidden, solo: !hidden && here.solo, ..plate.clone() })?;
                }
                Tr(TrackKind::Video, b + k.1)
            }
            None if first && w == seen => tr,
            None => {
                at += 1;
                add(e, TrackKind::Video, at, plate)?
            }
        };
        first = false;
        put_all(e, to, v, &mut out);
    }
    let mut from = 0;
    for (k, v) in subs {
        let t = &inner.subs[k.1];
        let like = settings(e.p, t, by);
        let muted = t.muted || !seen;
        let same = |e: &Ed, i: usize| {
            let x = &e.s.subs[i];
            let mine = |x: &Clip| v.iter().any(|s| over(s, x));
            !x.locked
                && (x.muted, &x.style, &x.language) == (muted, &like.style, &like.language)
                && x.clips.iter().all(|x| !mine(x))
                && (0..i).all(|j| e.s.subs[j].clips.iter().all(|x| out.contains(&x.id) || !mine(x)))
        };
        let i = match (from..e.s.subs.len()).find(|i| same(e, *i)) {
            Some(i) => i,
            None => add(e, TrackKind::Subtitle, from, Track { muted, ..like })?.1,
        };
        from = i + 1;
        put_all(e, Tr(TrackKind::Subtitle, i), v, &mut out);
    }
    Ok(out)
}
fn sounds(e: &mut Ed, tr: Tr, c: &Clip, inner: &Sequence, rows: Vec<(Tr, Vec<Clip>)>) -> Result<Vec<Id>> {
    let by = c.start - c.src_in;
    let (start, end) = (c.start, c.end());
    let here = e.t(tr).clone();
    let heard = on_air(&e.s.audio, &here);
    let mut out = vec![];
    let bare = bare(&here);
    if bare && here.feed.early() && rows.iter().any(|r| !plain(&inner.audio[r.0.1])) {
        return Err(lost(c, format!("track faders or effects inside, and {} sends before its fader", e.label(tr))));
    }
    if !bare && rows.iter().any(|r| !plain(&inner.audio[r.0.1])) {
        return Err(lost(c, format!("track faders or effects inside, and {} has some too", e.label(tr))));
    }
    if !bare && rows.len() > 1 && !linear(&here) {
        return Err(lost(c, format!("several tracks of sound inside, and the gate, dynamics or effects of {} work on them as one", e.label(tr))));
    }
    // (track inside, its place now)
    let mut went: HashMap<Id, Id> = HashMap::new();
    let mut taken: HashSet<Id> = HashSet::new();
    // what others duck under comes first
    let ears = |i: usize| duck::ears(inner.audio[i].id, &inner.audio[i].audio);
    let (mut now, later): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| ears(r.0.1).is_empty());
    now.extend(later);
    for (k, v) in now {
        let t = &inner.audio[k.1];
        let w = heard && on_air(&inner.audio, t);
        // what it listens to, and which track that is here by now
        let ears: Vec<(&'static str, Option<Id>)> = if bare { ears(k.1).into_iter().map(|(which, of)| (which, went.get(&of).copied())).collect() } else { vec![] };
        let like = if bare {
            // (what is set inside, on its way from here)
            let way = settings(e.p, &here, Time::ZERO).feed;
            let n = settings(e.p, t, by);
            Track { feed: Feed { format: t.feed.format, ..way }, ..n }
        } else {
            settings(e.p, &here, Time::ZERO)
        };
        let silent = |e: &Ed, i: Option<usize>| i.is_none_or(|i| e.s.audio[i].clips.iter().all(|x| !x.enabled || x.start >= end + DUCK_TAIL || x.end() <= start - DUCK_TAIL));
        let same = |e: &Ed, i: usize| {
            let x = &e.s.audio[i];
            let one = |which: &str, to: Option<Id>| match to {
                Some(to) => duck::named(&x.audio, which) == Some(to) && x.id != to,
                None if which == duck::SOURCE => silent(e, duck::place(&e.s, x)),
                // (a key that is not there is silence: so is this one, or nothing is the same)
                None => matches!(duck::ear(&e.s, x.id, &x.audio, which), duck::Ear::Gone(_)),
            };
            let own = |which: &str| ears.iter().any(|x| x.0 == which) || which == duck::SOURCE || duck::ear(&e.s, x.id, &x.audio, which) == duck::Ear::Own;
            let listens = || ears.iter().all(|(w, to)| one(w, *to)) && duck::LISTENS.iter().all(|(w, on)| !duck::switch(&x.audio, on) || own(w));
            !x.locked && !taken.contains(&x.id) && e.is_free(Tr(TrackKind::Audio, i), start, end) && on_air(&e.s.audio, x) == w && same_sound(x, &like, Time::ZERO) && listens()
        };
        let at = e.s.audio.iter().position(|x| x.id == here.id).unwrap_or(tr.1);
        let i = match std::iter::once(at).chain(0..e.s.audio.len()).find(|i| same(e, *i)) {
            Some(i) => i,
            None => {
                let mut like = Track { muted: !w, solo: w && here.solo, name: t.name.clone(), label: t.label, ..like };
                for (which, to) in &ears {
                    match to {
                        Some(to) => duck::set_named(&mut like.audio, which, Some(*to)),
                        None if *which == duck::SOURCE => duck::set_source(&mut like.audio, None),
                        // (it stays the one that is not there)
                        None => {}
                    }
                }
                let last = e.s.audio.iter().rposition(|x| taken.contains(&x.id)).unwrap_or(at).max(at);
                add(e, TrackKind::Audio, last + 1, like)?.1
            }
        };
        let to = e.s.audio[i].id;
        went.insert(t.id, to);
        taken.insert(to);
        put_all(e, Tr(TrackKind::Audio, i), v, &mut out);
    }
    Ok(out)
}
/// What lies beside a compound clip, and the transitions over its edges.
struct Edges {
    /// What ends where it begins; what begins where it ends, with a transition.
    prev: Option<ClipRef>,
    next: Option<ClipRef>,
}
impl Edges {
    /// After the clip was taken away.
    fn of(e: &Ed, tr: Tr, c: &Clip) -> Edges {
        let t = e.t(tr);
        Edges { prev: t.clips.iter().find(|x| x.end() == c.start).cloned(), next: t.clips.iter().find(|x| x.start == c.end()).cloned() }
    }
    fn give(self, e: &mut Ed, was: Id, c: &Clip, placed: &[Id]) -> Result<()> {
        let sound = e.track(was)?.0 == TrackKind::Audio;
        let find = |e: &Ed, id: Id| e.find(id).ok();
        // everything that is seen of one clip alone
        let alone = |e: &Ed, id: Id, a: Time, b: Time| {
            placed.iter().filter(|x| **x != id).filter_map(|x| find(e, *x)).all(|(tr, i)| {
                let x = e.c(tr, i);
                !x.enabled || !on_air(e.s.list(tr.0), e.t(tr)) || x.end() <= a || x.start >= b
            })
        };
        let home = |e: &Ed, id: Id| find(e, id).is_some_and(|(tr, _)| e.t(tr).id == was);
        let at = |e: &Ed, head: bool| {
            let mut v: Vec<Id> = placed.iter().copied().filter(|x| find(e, *x).is_some_and(|(tr, i)| (tr.0 != TrackKind::Subtitle) && if head { e.c(tr, i).start == c.start } else { e.c(tr, i).end() == c.end() })).collect();
            let shown = |x: Id| find(e, x).is_some_and(|(tr, i)| e.c(tr, i).enabled && on_air(e.s.list(tr.0), e.t(tr)));
            v.sort_by_key(|x| (!shown(*x), !home(e, *x)));
            v.first().copied()
        };
        let what = if sound { "a transition of its sound" } else { "a transition" };
        let sleeps = (active(&c.head).is_some(), self.next.as_ref().map_or_else(|| active(&c.tail).is_some(), |n| active(&n.head).is_some()));
        if c.fade_in.0 != 0 && !sleeps.0 || c.fade_out.0 != 0 && !sleeps.1 {
            return Err(lost(c, "a fade"));
        }
        if let Some(h) = &c.head {
            let x = at(e, true).filter(|x| alone(e, *x, c.start, c.start + if self.prev.is_some() { after_cut(h) } else { h.dur }) && (self.prev.is_none() || home(e, *x)));
            let x = x.and_then(|x| find(e, x)).filter(|(tr, i)| e.c(*tr, *i).head.is_none()).ok_or_else(|| lost(c, format!("{what} at its beginning")))?;
            let x = e.cm(x.0, x.1);
            x.head = Some(h.clone());
            x.fade_in = x.fade_in.max(c.fade_in);
        } else if let Some(u) = &self.prev {
            // something inside that began by itself would now begin out of its neighbour
            let x = at(e, true).filter(|x| home(e, *x)).and_then(|x| find(e, x)).filter(|(tr, i)| active(&e.c(*tr, *i).head).is_some());
            if x.is_some() {
                return Err(lost(c, format!("a transition inside, beside clip:{},", u.id)));
            }
        }
        if let Some(h) = &c.tail {
            let free = self.next.is_none();
            let x = at(e, false).filter(|x| !free || alone(e, *x, c.end() - h.dur, c.end())).and_then(|x| find(e, x)).filter(|(tr, i)| e.c(*tr, *i).tail.is_none());
            match x {
                Some(x) => {
                    let x = e.cm(x.0, x.1);
                    x.tail = Some(h.clone());
                    x.fade_out = x.fade_out.max(c.fade_out);
                }
                None if free && active(&c.tail).is_some() => return Err(lost(c, format!("{what} at its end"))),
                None => {}
            }
        }
        if let Some(n) = &self.next {
            let x = at(e, false).filter(|x| home(e, *x));
            if let Some(h) = active(&n.head) {
                let ok = x.is_some_and(|x| alone(e, x, c.end() - before_cut(h), c.end()));
                ensure!(ok, "{}", lost(c, format!("a transition into clip:{}", n.id)));
            }
            if let Some((tr, i)) = x.and_then(|x| find(e, x)).filter(|_| c.fade_out.0 != 0) {
                e.cm(tr, i).set_fade_out(c.fade_out)
            }
            if x.and_then(|x| find(e, x)).is_some_and(|(tr, i)| c.tail.is_none() && active(&e.c(tr, i).tail).is_some()) {
                return Err(lost(c, format!("a transition inside, beside clip:{},", n.id)));
            }
        }
        // a transition that slept beside it goes on sleeping
        if let Some((tr, i)) = self.prev.and_then(|u| find(e, u.id)).filter(|(tr, i)| e.t(*tr).adjacent_next(*i).is_none())
            && let Some(t) = e.cm(tr, i).tail.as_mut()
        {
            t.off = true
        }
        Ok(())
    }
}
