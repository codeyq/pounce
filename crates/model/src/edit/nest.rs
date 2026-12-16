//! Timelines as objects: creation, duplication, compound and multicam clips.
use super::grade::check_unlocked;
use super::primitives::{before_cut, cut_head, cut_tail, fresh_fx, fresh_grade, fresh_ids, fresh_links, lives, trim_head, trim_tail};
use super::refit::Met;
use super::source::{SLOP, Src, check_nesting, nested_below};
use super::transaction::{Ed, MAX_TIMELINE, Sel, Tr, all_or_nothing, settle_sequence, in_place, tx};
use super::whole::{self, Spot, settings};
use super::{PlaceMode, SourceSpec, place};
use crate::duck;
use crate::model::*;
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Frame rates a timeline can have: every frame boundary must be a whole number of flicks, so that cuts are exact.
pub fn check_rate(r: FrameRate) -> Result<()> {
    ensure!(timeline_rate(r), "{}/{} fps cannot be a timeline rate: use a standard rate such as {}", r.num, r.den, standard_rate(r));
    Ok(())
}
pub(crate) fn timeline_rate(r: FrameRate) -> bool {
    r.num > 0 && r.den > 0 && (1.0..=1000.0).contains(&r.fps()) && (FLICKS as i128 * r.den as i128) % r.num as i128 == 0
}
/// The closest standard rate (variable frame rate footage reports averages such as 29.83).
pub(crate) fn standard_rate(r: FrameRate) -> FrameRate {
    const STD: [(i32, i32); 13] = [
        (24000, 1001),
        (24, 1),
        (25, 1),
        (30000, 1001),
        (30, 1),
        (48000, 1001),
        (48, 1),
        (50, 1),
        (60000, 1001),
        (60, 1),
        (100, 1),
        (120000, 1001),
        (120, 1),
    ];
    let f = if r.num > 0 && r.den > 0 { r.fps() } else { 24.0 };
    STD.iter().map(|&(n, d)| FrameRate::new(n, d)).min_by(|a, b| (a.fps() - f).abs().total_cmp(&(b.fps() - f).abs())).unwrap()
}
pub(crate) fn unused_name(p: &Project, base: &str) -> String {
    // (names at a glance: no timeline is read for them)
    let names: Vec<String> = p.sequences.glances().map(|g| g.name).collect();
    let taken = |n: &str| names.iter().any(|s| sys::same_name(s, n));
    (1..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap()
}

/// Rate and size of a timeline for these pictures; None = they are too small for one.
pub fn timeline_format(v: &VideoStream) -> Option<(FrameRate, u32, u32)> {
    let [lo, hi] = crate::limits::SIDE;
    let rate = if timeline_rate(v.rate) && !v.vfr { v.rate } else { standard_rate(v.rate) };
    (v.width >= lo && v.height >= lo).then(|| (rate, v.width.min(hi) & !1, v.height.min(hi) & !1))
}
/// An empty name becomes "Timeline 1", "Timeline 2", ...
pub fn new_sequence(p: &mut Project, name: &str, rate: FrameRate, w: u32, h: u32, video_tracks: usize, audio_tracks: usize) -> Result<Id> {
    check_rate(rate)?;
    let [lo, hi] = crate::limits::SIDE;
    ensure!((lo..=hi).contains(&w) && (lo..=hi).contains(&h), "frame size {w}x{h} is out of range ({lo} to {hi})");
    ensure!(video_tracks <= 100 && audio_tracks <= 100, "a timeline starts with at most 100 tracks of a kind");
    let name = if name.is_empty() { unused_name(p, "Timeline") } else { name.into() };
    let mut track =
        |kind, prefix: &str, i: usize| Arc::new(Track { id: p.new_id(), kind, name: format!("{prefix}{}", i + 1), ..Default::default() });
    let video = (0..video_tracks).map(|i| track(TrackKind::Video, "V", i)).collect();
    let audio = (0..audio_tracks).map(|i| track(TrackKind::Audio, "A", i)).collect();
    Ok(p.add_sequence(Sequence {
        name,
        rate,
        // pictures are coded in pairs of rows and columns
        width: w & !1,
        height: h & !1,
        sample_rate: if p.default_sample_rate > 0 { p.default_sample_rate } else { 48000 },
        drop_frame: rate.is_ntsc() && rate.nominal() % 30 == 0,
        scaling: p.default_scaling,
        // (what has the size of a new timeline has its pixels)
        pixels: p.default_pixels.filter(|_| (w & !1, h & !1) == (p.default_w, p.default_h)),
        notes: p.notes.clone(),
        video,
        audio,
        ..Default::default()
    }))
}
/// Rate/size from the first video; clips appended in order.
pub fn sequence_from_media(p: &mut Project, medias: &[Id], name: &str) -> Result<Id> {
    ensure!(!medias.is_empty(), "no media given");
    let mut items = vec![];
    for id in medias {
        items.push(p.media_item(*id).with_context(|| format!("no media with id {id}"))?.clone());
    }
    let video = items.iter().find(|m| m.info.has_video() && !m.info.is_still()).or(items.iter().find(|m| m.info.has_video()));
    let (rate, w, h) = match video.and_then(|m| Some((m.info.is_still(), timeline_format(&m.info.video[0])?))) {
        Some((true, (_, w, h))) => (if timeline_rate(p.default_rate) { p.default_rate } else { standard_rate(p.default_rate) }, w, h),
        Some((false, f)) => f,
        None => (p.default_rate, p.default_w, p.default_h),
    };
    let name = if name.is_empty() { file_stem(&items[0].name).to_string() } else { name.into() };
    all_or_nothing(p, |p| {
        let seq = new_sequence(p, &name, rate, w, h, 1, 1)?;
        for id in medias {
            place(p, seq, &SourceSpec { media: *id, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None)?;
        }
        Ok(seq)
    })
}
/// Independent copy: new ids for the timeline, tracks, clips, effects, nodes and markers. An empty name becomes "X copy".
pub fn duplicate_sequence(p: &mut Project, seq: Id, name: &str) -> Result<Id> {
    let mut s = (**p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?).clone();
    let before: Vec<ClipRef> = s.tracks().flat_map(|t| &t.clips).cloned().collect();
    s.id = 0;
    s.name = if name.is_empty() { format!("{} copy", s.name) } else { name.into() };
    for m in &mut s.markers {
        let was = std::mem::replace(&mut m.id, p.new_id());
        if let Some(c) = m.cue.as_mut().filter(|c| c.of == 0) {
            c.of = was
        }
    }
    s.master_fx.iter_mut().for_each(|e| e.id = p.new_id());
    s.picture_fx_mut().for_each(|e| fresh_fx(p, e));
    crate::mixing::fresh(p, &mut s);
    if let Some(g) = s.grade.take() {
        s.grade = Some(Arc::new(fresh_grade(p, &g)));
    }
    let mut now = HashMap::new();
    for t in s.tracks_mut() {
        let t = Arc::make_mut(t);
        let was = std::mem::replace(&mut t.id, p.new_id());
        now.insert(was, t.id);
        t.afx.iter_mut().for_each(|e| e.id = p.new_id());
        t.clips.iter_mut().for_each(|c| fresh_ids(p, Arc::make_mut(c)));
    }
    crate::duck::follow(&mut s, &now);
    let clips = s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs).flat_map(|t| &mut Arc::make_mut(t).clips).map(Arc::make_mut);
    fresh_links(p, clips);
    crate::links::follow_tracks(&mut s, &now);
    crate::links::follow_timeline(&before, &mut s);
    Ok(p.add_sequence(s))
}

/// What became of `split_nested`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Apart {
    /// (the timeline that was shown, its copy, the clips that show the copy).
    pub clips: Vec<(Id, Id, Vec<Id>)>,
    /// (timeline, its copy) inside of what they show.
    pub inside: Vec<(Id, Id)>,
}
/// Gives compound and multicam clips copies of the timelines that they show, and of those inside of these, where another clip shows them too: what is
/// changed inside is theirs alone then. The picture and the sound linked to each other go together. `name`: of the copy, when there is one.
pub fn split_nested(p: &mut Project, seq: Id, clips: &[Id], name: &str) -> Result<Apart> {
    all_or_nothing(p, |p| {
        let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
        let mut given: Vec<ClipRef> = vec![];
        for id in clips {
            let c = s.clip(*id).with_context(|| format!("no clip {id}"))?;
            ensure!(c.is_nested(), "clip:{id} shows no timeline");
            let with = s.tracks().flat_map(|t| &t.clips).filter(|o| o.id == *id || c.link != 0 && o.link == c.link && o.is_nested() && o.sequence == c.sequence);
            for o in with {
                if !given.iter().any(|g| g.id == o.id) {
                    given.push(o.clone())
                }
            }
        }
        for c in &given {
            check_unlocked(p, seq, c.id)?
        }
        let nested = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).cloned().collect::<Vec<_>>();
        // what they show, through all levels
        let mut below: Vec<Id> = vec![];
        let mut todo: Vec<Id> = given.iter().map(|c| c.sequence).collect();
        while let Some(q) = todo.pop() {
            if let Some(s) = p.seq(q).filter(|_| !below.contains(&q)) {
                below.push(q);
                todo.extend(nested(s).iter().map(|c| c.sequence))
            }
        }
        // what nobody else shows is theirs already
        let mut own: HashSet<Id> = below.iter().copied().collect();
        loop {
            // (compositions show timelines too; what a timeline that is not read shows is seen at a glance, without reading it)
            let mut shown: HashSet<Id> = HashSet::new();
            for (k, s) in p.sequences.seen().filter(|(k, _)| !own.contains(k)) {
                match s {
                    Ok(s) => shown.extend(s.tracks().flat_map(|t| &t.clips).filter(|c| !(k == seq && given.iter().any(|g| g.id == c.id))).flat_map(|c| crate::comp::timelines_of(p, c))),
                    Err(l) => shown.extend(l.clips.iter().flat_map(|u| crate::comp::timelines_of_use(p, u))),
                }
            }
            shown.retain(|q| own.contains(q));
            if shown.is_empty() {
                break;
            }
            own.retain(|q| !shown.contains(q))
        }
        let copied: Vec<Id> = below.into_iter().filter(|q| !own.contains(q)).collect();
        let direct: Vec<Id> = {
            let mut v: Vec<Id> = vec![];
            for c in &given {
                if copied.contains(&c.sequence) && !v.contains(&c.sequence) {
                    v.push(c.sequence)
                }
            }
            v
        };
        ensure!(name.is_empty() || direct.len() < 2, "the clips show {} timelines: one name is not enough for their copies", direct.len());
        let mut now: HashMap<Id, Id> = HashMap::new();
        for q in &copied {
            let old = p.seq(*q).context("no timeline")?.name.clone();
            let free = (2..).map(|n| format!("{old} {n}")).find(|n| !p.sequences.glances().any(|s| s.name == *n)).unwrap_or_default();
            let n = duplicate_sequence(p, *q, if direct.contains(q) && !name.is_empty() { name } else { &free })?;
            now.insert(*q, n);
        }
        // the copies show copies, and so does what was theirs already
        for s in now.values().copied().chain(own.iter().copied()).collect::<Vec<_>>() {
            let Some(q) = p.seq(s).cloned() else { continue };
            for c in nested(&q).iter().filter(|c| now.contains_key(&c.sequence)) {
                if own.contains(&s) {
                    check_unlocked(p, s, c.id)?
                }
                crate::samples::shows_copy(p.clip_mut(s, c.id)?, now[&c.sequence])
            }
        }
        let mut out = Apart::default();
        for c in given.iter().filter(|c| now.contains_key(&c.sequence)) {
            crate::samples::shows_copy(p.clip_mut(seq, c.id)?, now[&c.sequence]);
            match out.clips.iter_mut().find(|x| x.0 == c.sequence) {
                Some(x) => x.2.push(c.id),
                None => out.clips.push((c.sequence, now[&c.sequence], vec![c.id])),
            }
        }
        out.inside = copied.iter().filter(|q| !direct.contains(q)).map(|q| (*q, now[q])).collect();
        // (a part that shows another timeline than the next one is no part of it)
        settle_sequence(p, seq);
        Ok(out)
    })
}

// ------------------------------------------------------------------ compound clips
/// What became of `make_compound_with`.
#[derive(Clone, Debug, Default)]
pub struct Nested {
    /// The timeline inside.
    pub timeline: Id,
    /// The compound clips; 0 = there is none of that kind.
    pub video: Id,
    pub audio: Id,
    /// What looks or sounds different, in words.
    pub differs: Vec<String>,
}
/// Moves clips into a timeline of their own and puts a compound clip in their place. What is seen and heard stays the same; where that cannot be it
/// is refused. (timeline, clip of the picture or 0)
pub fn make_compound(p: &mut Project, seq: Id, clips: &[Id], name: &str) -> Result<(Id, Id)> {
    make_compound_with(p, seq, clips, name, false).map(|n| (n.timeline, n.video))
}
/// `force`: also when it will look or sound different.
pub fn make_compound_with(p: &mut Project, seq: Id, clips: &[Id], name: &str, force: bool) -> Result<Nested> {
    let mut made = None;
    let out = tx(p, seq, |e| {
        let sel = e.select(clips, false)?;
        let (a, b) = sel.iter().map(|s| e.c(s.tr, s.i)).fold((Time::MAX, Time::ZERO), |(a, b), c| (a.min(c.start), b.max(c.end())));
        let (a, b) = (e.s.rate.snap_down(a), e.s.rate.from_frame(e.s.rate.to_frame(b + e.fd() - Time(1))));
        let w = whole::plan(e, &sel, a, b);
        ensure!(force || w.differs.is_empty(), "as a compound clip this would look or sound different: {}", w.differs.join("; "));
        let name = if name.is_empty() { unused_name(e.p, "Compound Clip") } else { name.to_string() };
        // where the timeline inside begins
        let base = a - w.lead;
        let mut inner = Sequence {
            id: e.p.new_id(),
            name: name.clone(),
            rate: e.s.rate,
            width: e.s.width,
            height: e.s.height,
            sample_rate: e.s.sample_rate,
            drop_frame: e.s.drop_frame,
            start_tc: if w.timecode { e.s.start_tc + base } else { Time::ZERO },
            scaling: e.s.scaling,
            bin: e.s.bin,
            // (everything around, and both eyes, are so inside as well)
            sphere: e.s.sphere,
            stereo: e.s.stereo,
            ..Default::default()
        };
        // lowest and highest selected track per kind
        let range = |k: TrackKind| {
            let i = sel.iter().filter(|s| s.tr.0 == k).map(|s| s.tr.1);
            i.clone().min().zip(i.max())
        };
        let mut places: HashMap<Tr, usize> = HashMap::new();
        let mut ids: HashMap<Id, Id> = HashMap::new();
        for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
            let Some((lo, hi)) = range(k) else { continue };
            let half = if k == TrackKind::Audio { &w.audio } else { &w.video };
            let (inside, hidden) = half.as_ref().map_or((false, false), |h| (h.inside, h.hidden));
            let more = w.keys.iter().copied().filter(|i| k == TrackKind::Audio && !(lo..=hi).contains(i));
            for i in (lo..=hi).chain(more) {
                let t = e.s.list(k)[i].clone();
                let used = sel.iter().any(|s| s.tr == Tr(k, i));
                let kept = inside || k == TrackKind::Subtitle;
                let mut n = settings(e.p, &t, Time::ZERO - base);
                n.muted = kept && t.muted || k == TrackKind::Video && hidden;
                n.solo = kept && t.solo && used;
                // (buses, sends and groups are of the timeline around it)
                n.feed = crate::mixing::Feed { format: n.feed.format, ..Default::default() };
                if !kept || !used && !w.keys.contains(&i) {
                    (n.audio, n.afx, n.feed) = Default::default();
                }
                ids.insert(t.id, n.id);
                places.insert(Tr(k, i), inner.list(k).len());
                inner.list_mut(k).push(Arc::new(n));
            }
        }
        // what they duck under is inside; the others listen to nothing there
        for t in &mut inner.audio {
            for (k, _) in duck::LISTENS {
                if let Some(of) = duck::named(&t.audio, k) {
                    duck::set_named(&mut Arc::make_mut(t).audio, k, Some(ids.get(&of).copied().unwrap_or(of)))
                }
            }
            if t.afx.iter().any(|e| duck::fx_key(e).is_some()) {
                duck::fx_follow(&mut Arc::make_mut(t).afx, &ids)
            }
        }
        for (tr, mut c) in into(e, &sel, &w)? {
            c.start -= base;
            Arc::make_mut(&mut inner.list_mut(tr.0)[places[&tr]]).clips.push(Arc::new(c));
        }
        let link = if w.video.is_some() && w.audio.is_some() { e.p.new_id() } else { 0 };
        let mut halves = [0, 0];
        for (n, (k, half)) in [(TrackKind::Video, w.video), (TrackKind::Audio, w.audio)].into_iter().enumerate() {
            let Some(half) = half else { continue };
            let tr = match half.spot {
                Spot::On(i) => Tr(k, i),
                Spot::New(i, like) => {
                    let tr = e.new_track(k, Some(i), "")?;
                    let n = settings(e.p, &like, Time::ZERO);
                    let t = e.tm(tr);
                    (t.muted, t.solo, t.audio, t.afx, t.feed) = (n.muted, n.solo, n.audio, n.afx, n.feed);
                    tr
                }
            };
            let id = e.p.new_id();
            e.put(
                tr,
                Clip {
                    id,
                    link,
                    kind: ClipKind::Compound,
                    sequence: inner.id,
                    name: name.clone(),
                    start: a,
                    dur: b - a + half.rings,
                    src_in: w.lead,
                    head: half.head,
                    tail: half.tail,
                    fade_in: half.fades.0,
                    fade_out: half.fades.1,
                    ..Default::default()
                },
            );
            halves[n] = id;
        }
        let inside = inner.tracks().flat_map(|t| &t.clips).flat_map(|c| crate::comp::timelines_of(e.p, c)).map(|q| nested_below(e.p, q) + 1);
        check_nesting(e.p, e.s.id, inside.max().unwrap_or(0), &name)?;
        let out = Nested { timeline: inner.id, video: halves[0], audio: halves[1], differs: w.differs };
        made = Some(e.settled(inner));
        Ok(out)
    })?;
    p.sequences.extend(made.map(|s| (s.id, Arc::new(s))));
    Ok(out)
}
/// What goes inside, taken out of the timeline: as long as it is seen, without the transitions that stay outside (times are still those outside).
pub(super) fn into(e: &mut Ed, sel: &[Sel], w: &whole::Whole) -> Result<Vec<(Tr, Clip)>> {
    for id in &w.asleep {
        let (tr, i) = e.find(*id)?;
        if let Some(t) = e.cm(tr, i).tail.as_mut() {
            t.off = true
        }
    }
    let mut inside = e.take(sel);
    // a link never spans timelines: clips whose partners stay outside are linked among themselves
    let outside: HashSet<Id> = e.s.tracks().flat_map(|t| &t.clips).map(|c| c.link).collect();
    fresh_links(e.p, inside.iter_mut().map(|x| &mut x.1).filter(|c| outside.contains(&c.link)));
    for (tr, c) in &mut inside {
        let src = e.src(*tr, c);
        let id = c.id;
        for (_, head, tail) in w.more.iter().filter(|m| m.0 == id) {
            trim_head(c, Time::ZERO - *head, &src);
            trim_tail(c, *tail, &src);
        }
        let fades = w.audio.as_ref().filter(|_| tr.0 == TrackKind::Audio).map_or((Time::ZERO, Time::ZERO), |h| h.fades);
        if w.heads.contains(&c.id) {
            c.head = None;
            if fades.0.0 > 0 {
                c.set_fade_in(Time::ZERO)
            }
        }
        if w.tails.contains(&c.id) {
            c.tail = None;
            if fades.1.0 > 0 {
                c.set_fade_out(Time::ZERO)
            }
        }
    }
    Ok(inside)
}
/// What a compound clip itself was given, which its contents cannot carry.
fn set_on_clip(c: &Clip, sound: bool) -> Vec<&'static str> {
    [
        (!c.video.is_empty() || !c.audio.is_empty() || !c.gen_params.is_empty() || c.channel_mode != 0 || !c.channel_order.is_empty(), "its own settings"),
        (!c.fx.is_empty() || !c.afx.is_empty(), "effects"),
        (c.grade.is_some() || !c.versions.is_empty(), "a grade"),
        (c.group != 0, "a grade group"),
        (c.stabilization.is_some(), "a stabilisation"),
        // (those of sound that sleep under a transition go back with it)
        (!sound && (c.fade_in.0 != 0 || c.fade_out.0 != 0), "a fade"),
        (!c.note.is_empty(), "a note"),
    ]
    .into_iter()
    .filter_map(|(is, what)| is.then_some(what))
    .collect()
}
/// What the timeline inside does to everything on its tracks of this kind.
fn set_on_timeline(s: &Sequence, k: TrackKind) -> Vec<&'static str> {
    let sound = k == TrackKind::Audio;
    [
        (!sound && s.grade.is_some(), "a timeline grade inside"),
        (!sound && !s.sizing.is_empty(), "an output sizing inside"),
        (!sound && s.picture_fx().next().is_some(), "effects on tracks or on the timeline inside"),
        (sound && (!s.master.is_empty() || !s.master_fx.is_empty() || s.master_muted), "a master bus that is set inside"),
        (sound && s.audio.iter().any(|t| !t.clips.is_empty() && !t.feed.straight()), "buses, sends or groups inside"),
    ]
    .into_iter()
    .filter_map(|(is, what)| is.then_some(what))
    .collect()
}
/// Markers of a compound clip and inside it, at their place on the timeline around it.
fn outside_markers(inner: &Sequence, clips: &[(Tr, Clip)], a: Time, b: Time) -> Vec<Marker> {
    let moved = |m: &Marker, by: Time| Marker { t: m.t + by, ..m.clone() };
    let own = clips.iter().flat_map(|(_, c)| c.markers.iter().map(move |m| moved(m, c.start - c.key_origin)));
    let c = &clips[0].1;
    own.chain(inner.markers.iter().map(|m| moved(m, c.start - c.src_in))).filter(|m| m.t >= a && m.t < b).collect()
}
/// Replaces a Compound clip (and its linked sound) by the clips inside, trimmed to the used range and stacked in the same order.
/// Needs normal speed; grade and effects of the compound clip itself would be lost, so they must be removed first.
pub fn decompose(p: &mut Project, seq: Id, clip: Id) -> Result<()> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        let c = e.c(tr, i).clone();
        ensure!(c.kind == ClipKind::Compound, "'{}' is not a compound clip", c.name);
        let mut all = vec![(tr, c.clone())];
        all.extend(
            e.partners(tr, i)
                .into_iter()
                .map(|s| (s.tr, e.c(s.tr, s.i).clone()))
                .filter(|(x, p)| x.0 != tr.0 && p.kind == ClipKind::Compound && p.sequence == c.sequence),
        );
        for (_, c) in &all {
            ensure!(c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.len() < 2, "'{}' is retimed: set it to 100 % first", c.name);
        }
        let inner = e.p.seq(c.sequence).with_context(|| format!("no timeline with id {}", c.sequence))?.clone();
        let mut lost: Vec<&str> = all.iter().flat_map(|(tr, c)| set_on_clip(c, tr.0 == TrackKind::Audio)).collect();
        for (tr, _) in &all {
            lost.extend(set_on_timeline(&inner, tr.0));
        }
        // (in a frame of the same shape they look the same)
        let mut met = Met::new(e.p, (inner.width, inner.height), &e.s, inner.video.iter().flat_map(|t| &t.clips).map(|c| &**c));
        if all.iter().any(|x| x.0.0 == TrackKind::Video) && !met.alike() {
            lost.push("a frame size of another shape");
        }
        if inner.sphere != e.s.sphere && all.iter().any(|x| x.0.0 == TrackKind::Video) {
            lost.push(if inner.sphere { "a picture of everything around (this timeline has none)" } else { "a flat picture (this timeline shows everything around)" });
        }
        // one that goes on outside has nothing to go on in there
        let across = |t: &Track, (a, b): (Time, Time)| {
            let over = |x: Time, y: Time| [a, b].iter().any(|p| x < *p && *p < y);
            t.clips.iter().enumerate().any(|(i, x)| {
                let head = x.head.as_ref().filter(|h| !h.off).is_some_and(|h| {
                    let before = if t.adjacent_prev(i).is_some() { before_cut(h) } else { Time::ZERO };
                    over(x.start - before, x.start - before + h.dur)
                });
                head || x.tail.as_ref().is_some_and(|h| !h.off && t.adjacent_next(i).is_none() && over(x.end() - h.dur, x.end()))
            })
        };
        for (tr, c) in &all {
            if inner.list(tr.0).iter().any(|t| across(t, (c.src_in, c.src_in + c.dur))) {
                lost.push("a transition inside that its edge falls into");
                break;
            }
        }
        // nor has one of its own that goes on in another part of it
        for (tr, c) in &all {
            let t = e.t(*tr);
            let i = t.clips.iter().position(|x| x.id == c.id).context("clip")?;
            let (f, l) = (crate::through::first_part(t, i), crate::through::last_part(t, i));
            let (head, tail) = crate::through::reach(t, i);
            let edges: Vec<Time> = [(i > f).then_some(c.start), (i < l).then_some(c.end())].into_iter().flatten().collect();
            if edges.iter().any(|p| head.is_some_and(|x| x > *p) || tail.is_some_and(|x| x < *p)) {
                lost.push("a transition that goes on in another part of it");
                break;
            }
        }
        ensure!(lost.is_empty(), "'{}' has {}, which would be lost: reset that first", c.name, lost.join(", "));
        let markers = outside_markers(&inner, &all, c.start, c.end());
        for mut m in markers {
            m.id = e.p.new_id();
            let i = e.s.markers.partition_point(|x| x.t <= m.t);
            e.s.markers.insert(i, m);
        }
        // (compound clip it came out of, track inside, clip)
        let mut new: Vec<(usize, Tr, Clip)> = vec![];
        for (from, (tr, c)) in all.iter().enumerate() {
            let kinds: &[TrackKind] = if tr.0 == TrackKind::Video { &[TrackKind::Video, TrackKind::Subtitle] } else { &[TrackKind::Audio] };
            for kind in kinds {
                for (k, t) in inner.list(*kind).iter().enumerate() {
                    for x in &t.clips {
                        let (a, b) = (c.start - c.src_in + x.start, c.start - c.src_in + x.end());
                        // sound stays where it is between frames
                        let on = |t: Time| if *kind == TrackKind::Audio { t } else { e.snap(t) };
                        let (a, b) = (on(a).max(c.start), on(b).min(c.end()));
                        if a >= b {
                            continue;
                        }
                        // x keeps its content: cut what lies outside the compound clip
                        let src = e.src(Tr(*kind, 0), x);
                        let mut n = Clip::clone(x);
                        // what was usual inside may not be usual here
                        if *kind == TrackKind::Video && inner.scaling != e.s.scaling && n.video.find("fit").is_none() {
                            n.video.set_f(crate::schemas::clip_video(), "fit", inner.scaling as f32)?;
                        }
                        let (head, tail) = (a - (c.start - c.src_in + x.start), b - (c.start - c.src_in + x.end()));
                        let lives = lives(t, x);
                        // (what lies at an edge that is not in there is not here)
                        if head.0 > 0 {
                            cut_head(&mut n, head, lives, &src);
                            n.head = None
                        } else {
                            trim_head(&mut n, head, &src)
                        }
                        if tail.0 < 0 {
                            cut_tail(&mut n, -tail, lives, &src);
                            n.tail = None
                        } else {
                            trim_tail(&mut n, tail, &src)
                        }
                        n.start = a;
                        n.dur = b - a;
                        n.enabled &= c.enabled;
                        if n.label == LabelColor::None {
                            n.label = c.label;
                        }
                        fresh_ids(e.p, &mut n);
                        if *kind != TrackKind::Audio {
                            met.clip(e.p, &mut n)
                        }
                        new.push((from, Tr(*kind, k), n));
                    }
                }
            }
        }
        fresh_links(e.p, new.iter_mut().map(|x| &mut x.2));
        // one after the other: the place of one that still lies there is not free
        for (from, (_, c)) in all.iter().enumerate() {
            let mine: Vec<(Tr, Clip)> = new.extract_if(.., |n| n.0 == from).map(|n| (n.1, n.2)).collect();
            let (tr, i) = e.find(c.id)?;
            e.take(&[Sel { tr, i, id: c.id, explicit: true }]);
            whole::unfold(e, tr, c, &inner, mine)?;
        }
        met.told(seq);
        Ok(())
    })
}

// ------------------------------------------------------------------ multicam
/// offsets = start of each media on the common clock. One video+audio track pair per media, in order; sub-frame offsets stay exact.
pub fn make_multicam(p: &mut Project, medias: &[Id], offsets: &[Time], name: &str, rate: FrameRate) -> Result<Id> {
    check_rate(rate)?;
    ensure!(!medias.is_empty() && medias.len() == offsets.len(), "a multicam timeline needs media and one offset for each");
    let zero = offsets.iter().copied().min().unwrap_or_default();
    let mut items = vec![];
    for id in medias {
        items.push(p.media_item(*id).with_context(|| format!("no media with id {id}"))?.clone());
    }
    let first = items.iter().find_map(|m| m.info.video.first());
    let (w, h) = first.and_then(timeline_format).map_or((p.default_w, p.default_h), |f| (f.1, f.2));
    let name = if name.is_empty() { unused_name(p, "Multicam") } else { name.into() };
    let mut s = Sequence {
        id: p.new_id(),
        name,
        rate,
        width: w,
        height: h,
        multicam: true,
        sphere: crate::around::all_around(&items, (w, h)),
        stereo: crate::around::all_eyes(&items),
        start_tc: rate.snap_down(zero.max(Time::ZERO)),
        drop_frame: rate.is_ntsc() && rate.nominal() % 30 == 0,
        ..Default::default()
    };
    for (i, (m, offset)) in items.iter().zip(offsets).enumerate() {
        let at = *offset - zero;
        ensure!(at <= MAX_TIMELINE, "the media start more than {} apart", MAX_TIMELINE.clock());
        let link = p.new_id();
        for k in [TrackKind::Video, TrackKind::Audio] {
            let has = if k == TrackKind::Video { m.info.has_video() } else { m.info.has_audio() };
            let src = Src::media(m, 0, Some(k));
            let mut c = Clip {
                link: if m.info.has_video() && m.info.has_audio() { link } else { 0 },
                media: m.id,
                name: m.name.clone(),
                ..Default::default()
            };
            c.start = rate.from_frame(rate.to_frame(at + rate.frame_dur() - Time(1)));
            c.src_in = c.start - at;
            c.dur = rate.snap_down(src.end.map_or(Time::SECOND * 5, |end| end - c.src_in + SLOP));
            let mut t = Track {
                id: p.new_id(),
                kind: k,
                name: format!("{}{}", if k == TrackKind::Video { "V" } else { "A" }, i + 1),
                ..Default::default()
            };
            if has {
                ensure!(c.dur.0 > 0, "'{}' is shorter than one frame", m.name);
                c.id = p.new_id();
                t.clips.push(Arc::new(c));
            }
            s.list_mut(k).push(Arc::new(t));
        }
    }
    Ok(p.add_sequence(s))
}
/// Shows another angle from t on (cut: the clip and its linked sound are cut there, the sound keeps its angle), or in the whole clip.
pub fn switch_angle(p: &mut Project, seq: Id, clip: Id, t: Time, angle: u32, cut: bool) -> Result<()> {
    in_place(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        let c = e.c(tr, i);
        ensure!(c.kind == ClipKind::Multicam, "'{}' is not a multicam clip", c.name);
        let n = e.p.seq(c.sequence).map_or(0, |s| s.list(if tr.0 == TrackKind::Audio { TrackKind::Audio } else { TrackKind::Video }).len());
        ensure!((angle as usize) < n, "'{}' has no angle {}: it has {n}", c.name, angle + 1);
        let (start, end, t) = (c.start, c.end(), e.snap(t));
        ensure!(!cut || start <= t && t < end, "{} is not inside '{}' ({} to {})", e.tc(t), c.name, e.tc(start), e.tc(end));
        let mut id = clip;
        if cut && t > start {
            id = e.cut(tr, i, t, true)?;
        }
        let (tr, i) = e.find(id)?;
        e.cm(tr, i).angle = angle;
        Ok(())
    })
}
