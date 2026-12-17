//! Copy and paste. The payload is self-contained JSON: clips with relative times and track offsets, the media they use and the
//! timelines they contain, so it can be pasted into another project.
use super::grade::node_later;
use super::primitives::{fresh_fx, fresh_grade, fresh_ids, fresh_links, trim_head, trim_tail};
use super::refit::Met;
use super::source::{SLOP, Src, check_nesting, nested_below, nests};
use super::transaction::{Ed, Tr, all_or_nothing, in_place, tx};
use super::{PasteAttrs, PlaceMode};
use crate::comp::{Comp, fresh_comp};
use crate::model::*;
use crate::params::ParamSet;
use crate::validate::clip_errors;
use pn_base::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
pub(super) struct Payload {
    pounce: String,
    /// Of the format of the file of the project that it was copied from: what 0.4.x copied (no number) says contrast and saturation of a node
    /// otherwise in its expressions (`older_numbers`).
    #[serde(default)]
    minor: u32,
    /// Project uuid and file: pasting back into it reuses timelines by id.
    pub project: String,
    #[serde(default)]
    file: String,
    /// Of the timeline that they were copied from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    frame: Option<(u32, u32)>,
    pub clips: Vec<Item>,
    #[serde(default)]
    media: Vec<MediaItem>,
    #[serde(default)]
    sequences: Vec<Sequence>,
    #[serde(default)]
    comps: Vec<Comp>,
    /// Of a range: empty time before the first clip, and how long it is (time that an insert opens).
    #[serde(default, skip_serializing_if = "dflt")]
    pub(super) lead: Time,
    /// When the earliest of them began.
    #[serde(default, skip_serializing_if = "dflt")]
    at: Time,
    #[serde(default, skip_serializing_if = "dflt")]
    pub(super) span: Time,
    /// Of the clips, here and inside: another project gets them with their grades.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<GradeGroup>,
    /// Colour spaces of one's own that the project carries: another one gets those that the clips name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) spaces: Vec<crate::own_spaces::OwnSpace>,
}
/// A copied clip: `start` counts from the earliest copied clip.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Item {
    pub track: TrackKind,
    pub index: usize,
    pub clip: Clip,
}
impl Payload {
    /// What is pasted into `into`.
    pub fn parse(v: &Value, into: &Project) -> Result<Payload> {
        ensure!(v.get("pounce").and_then(Value::as_str) == Some("clips"), "the clipboard does not hold Pounce clips");
        let mut p = Payload::deserialize(v).context("damaged clipboard")?;
        ensure!(!p.clips.is_empty(), "the clipboard is empty");
        // (what 0.4.x copied says contrast and saturation of a node in its numbers, also where it copied from a film of minor 8: every expression
        // that came without the one of now; what it names of nodes that did not come along is read as they are where it is pasted)
        let mut clips: Vec<&mut Clip> = p.clips.iter_mut().map(|i| &mut i.clip).collect();
        crate::older_numbers::pasted_of_04(&mut clips, &mut p.sequences, &mut p.comps, &mut p.groups, &mut p.media, into);
        p.minor = p.minor.max(FORMAT_MINOR);
        Ok(p)
    }
    /// As it is put on the clipboard: what versions before 8 read of its expressions is said as `from`, the project that it comes from, names things.
    pub fn value(&self, from: &Project) -> Result<Value> {
        let a = crate::older_numbers::Apart::of(from).clips(self.clips.iter().map(|i| &i.clip)).timelines(&self.sequences).comps(&self.comps);
        Ok(a.groups(&self.groups).media(&self.media).write(|| serde_json::to_value(self))?)
    }
    /// The first copied clip of pictures, or of sound.
    pub fn first(&self, sound: bool) -> Option<Clip> {
        self.clips.iter().find(|i| (i.track == TrackKind::Audio) == sound).map(|i| i.clip.clone())
    }
    /// The first copied clip of pictures as it is in this timeline, which may have another size, for its attributes to be put onto these clips.
    pub fn picture(&self, p: &Project, seq: Id, clips: &[Id]) -> Option<Clip> {
        let mut c = self.first(false)?;
        if let (Some(from), Some(s)) = (self.frame, p.seq(seq)) {
            let mut met = Met::new(p, from, s, std::iter::once(&c));
            met.clip(p, &mut c);
            // what is changed here is the clip that they come from
            met.of(clips).told(seq)
        }
        Some(c)
    }
}

/// Copies exactly the given clips (expand links first when partners should come along); captions that come with a clip are as long as the clips.
pub fn copy_clips(p: &Project, seq: Id, clips: &[Id]) -> Result<Value> {
    copied(p, seq, clips, false)
}
/// When on the timeline the earliest of what was copied began.
pub fn copied_at(payload: &Value) -> Time {
    payload.get("at").and_then(|t| serde_json::from_value(t.clone()).ok()).unwrap_or_default()
}
/// `range`: everything in a stretch of time, which is as long as it is.
pub(super) fn copied(p: &Project, seq: Id, clips: &[Id], range: bool) -> Result<Value> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    ensure!(!clips.is_empty(), "no clips given");
    let mut want: HashSet<Id> = clips.iter().copied().collect();
    let mut out = vec![];
    for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
        for (index, t) in s.list(k).iter().enumerate() {
            out.extend(t.clips.iter().filter(|c| want.remove(&c.id)).map(|c| Item { track: k, index, clip: Clip::clone(c) }));
        }
    }
    if let Some(missing) = want.iter().min() {
        bail!("no clip with id {missing}");
    }
    // captions that go with clips are as long as these: what reaches past them moves nothing (G-97 h)
    let shapes: Vec<(Time, Time)> = out.iter().filter(|i| i.track != TrackKind::Subtitle && !range).map(|i| (i.clip.start, i.clip.end())).collect();
    let (a, b) = (shapes.iter().map(|x| x.0).min().unwrap_or_default(), shapes.iter().map(|x| x.1).max().unwrap_or_default());
    // (one that comes with its clip and lies beside all of them says nothing that is copied)
    let with: HashSet<Id> = out.iter().filter(|i| i.track != TrackKind::Subtitle && i.clip.link != 0 && !range).map(|i| i.clip.link).collect();
    out.retain(|i| i.track != TrackKind::Subtitle || !with.contains(&i.clip.link) || i.clip.start < b && a < i.clip.end());
    for i in out.iter_mut().filter(|i| i.track == TrackKind::Subtitle && i.clip.start < b && a < i.clip.end()) {
        let (src, c) = (Src::of(p, &i.clip, Some(i.track)), &mut i.clip);
        if c.end() > b {
            trim_tail(c, b - c.end(), &src)
        }
        if c.start < a {
            trim_head(c, a - c.start, &src)
        }
    }
    let t0 = out.iter().map(|i| i.clip.start).min().unwrap_or_default();
    let (mut media, mut sequences, mut comps) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut todo: Vec<Clip> = out.iter().map(|i| i.clip.clone()).collect();
    let mut groups: HashSet<Id> = HashSet::new();
    while let Some(c) = todo.pop() {
        groups.insert(c.group);
        let (mut files, mut nested): (HashSet<Id>, HashSet<Id>) = (c.all_media().chain(crate::transition::pictures(&c)).collect(), c.all_sequences().collect());
        for g in comps_of(&c).into_iter().filter_map(|id| p.comp(id)) {
            let (m, s) = g.sources();
            files.extend(m);
            nested.extend(s);
            comps.insert(g.id, Comp::clone(g));
        }
        // (and what goes with a recording, as `project op=copy` takes it: its synced sound, its mattes, the right eye of a pair, and what goes with those)
        let mut files: Vec<Id> = files.into_iter().collect();
        while let Some(id) = files.pop() {
            let Some(m) = p.media_item(id) else { continue };
            if media.insert(m.id, MediaItem::clone(m)).is_none() {
                files.extend(m.synced.iter().map(|s| s.media).chain(m.mattes.iter().map(|a| a.media)).chain(m.decode.right_eye.map(|e| e.media)));
            }
        }
        for n in nested.into_iter().filter_map(|id| p.seq(id)) {
            if sequences.insert(n.id, Sequence::clone(n)).is_none() {
                todo.extend(n.tracks().flat_map(|t| &t.clips).map(|c| Clip::clone(c)));
            }
        }
    }
    out.iter_mut().for_each(|i| i.clip.start -= t0);
    let payload = Payload {
        pounce: "clips".into(),
        minor: FORMAT_MINOR,
        project: p.uuid.clone(),
        file: p.path.clone(),
        frame: Some((s.width, s.height)),
        clips: out,
        media: media.into_values().collect(),
        sequences: sequences.into_values().collect(),
        comps: comps.into_values().collect(),
        lead: Time::ZERO,
        at: t0,
        span: Time::ZERO,
        groups: p.groups.iter().filter(|g| groups.contains(&g.id)).cloned().collect(),
        spaces: p.spaces.clone(),
    };
    payload.value(p)
}
/// The compositions a clip uses.
fn comps_of(c: &Clip) -> Vec<Id> {
    let own = (c.kind == ClipKind::Comp).then_some(c.comp);
    own.into_iter().chain(c.fx.iter().map(|f| f.comp).filter(|i| *i != 0)).chain(c.transition_comps()).collect()
}

/// The same graph, whatever its nodes and windows are numbered.
fn alike(a: &Option<Arc<Grade>>, b: &Option<Arc<Grade>>) -> bool {
    let plain = |g: &Arc<Grade>| {
        let mut g = Grade::clone(g);
        let map: HashMap<Id, Id> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i as Id + 1)).collect();
        g.map_ids(|id: Id| map.get(&id).copied().unwrap_or(0));
        for n in &mut g.nodes {
            n.windows.iter_mut().for_each(|w| w.id = 0);
        }
        g
    };
    match (a, b) {
        (Some(a), Some(b)) => plain(a) == plain(b),
        (a, b) => a.is_none() && b.is_none(),
    }
}
/// The same effects, whatever their ids.
fn alike_fx(a: &[Effect], b: &[Effect]) -> bool {
    let bare = |e: &Effect| Effect { id: 0, masks: vec![], ..e.clone() };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| bare(x) == bare(y) && x.masks.len() == y.masks.len() && x.masks.iter().zip(&y.masks).all(|(x, y)| x.states == y.states))
}
/// Makes the payload's media and timelines available in p and points its clips at them.
fn import(p: &mut Project, load: &mut Payload) -> Result<()> {
    // copies of a file made outside Pounce share its uuid
    let home = !load.project.is_empty() && load.project == p.uuid && load.file == p.path;
    crate::own_spaces::remember(p, &load.spaces);
    let mut media: HashMap<Id, Id> = HashMap::new();
    let mut added = vec![];
    for m in std::mem::take(&mut load.media) {
        // an id says nothing about the content: it only decides between several items of the same file
        let same = |x: &&Arc<MediaItem>| {
            x.path == m.path
                || if m.info.fingerprint != 0 {
                    x.info.fingerprint == m.info.fingerprint
                } else {
                    home && x.id == m.id && x.name == m.name && x.info == m.info
                }
        };
        let old = p.media.get(&m.id).filter(same).or_else(|| p.media.values().find(same)).map(|x| x.id);
        let id = m.id;
        let new = old.unwrap_or_else(|| {
            let n = p.add_media(MediaItem { id: 0, bin: 0, ..m });
            added.push(n);
            n
        });
        media.insert(id, new);
    }
    // what a new item names of the payload is what that became here; what did not come along is not there
    for id in added {
        let Ok(m) = p.media_mut(id) else { continue };
        m.synced.retain_mut(|s| media.get(&s.media).map(|n| s.media = *n).is_some());
        m.mattes.retain_mut(|a| media.get(&a.media).map(|n| a.media = *n).is_some());
        m.decode.right_eye = m.decode.right_eye.and_then(|e| media.get(&e.media).map(|n| crate::around::RightEye { media: *n, ..e }));
    }
    // timelines that are here already: by id at home, elsewhere only when nothing in them differs
    let mut here: HashSet<Id> = load.sequences.iter().filter(|s| p.seq(s.id).is_some_and(|x| home || **x == **s)).map(|s| s.id).collect();
    loop {
        let foreign = |c: &ClipRef| {
            crate::transition::pictures(c).any(|i| media.get(&i) != Some(&i))
                || c.media != 0 && media.get(&c.media) != Some(&c.media)
                || c.is_nested() && !here.contains(&c.sequence)
        };
        let differs = |s: &&Sequence| !home && here.contains(&s.id) && s.tracks().flat_map(|t| &t.clips).any(foreign);
        let Some(id) = load.sequences.iter().find(differs).map(|s| s.id) else { break };
        here.remove(&id);
    }
    let mut seqs: HashMap<Id, Id> = HashMap::new();
    // compositions: the same ones at home, elsewhere one that is equal in everything, else a copy
    let mut comps: HashMap<Id, Id> = HashMap::new();
    let mut new_comps = vec![];
    for g in std::mem::take(&mut load.comps) {
        let moved = |g: &Comp| {
            let (m, s) = g.sources();
            m.iter().any(|m| media.get(m) != Some(m)) || s.iter().any(|s| !here.contains(s))
        };
        let same = p.comp(g.id).is_some_and(|x| home || **x == g && !moved(&g));
        let id = g.id;
        comps.insert(id, if same { id } else { p.new_id() });
        if !same {
            new_comps.push(g);
        }
    }
    let mut new = vec![];
    for s in std::mem::take(&mut load.sequences) {
        let known = here.contains(&s.id);
        seqs.insert(s.id, if known { s.id } else { p.new_id() });
        if !known {
            new.push(s);
        }
    }
    // a group that is here already with the same grades, else a new one
    let mut groups: HashMap<Id, Id> = HashMap::new();
    for g in std::mem::take(&mut load.groups) {
        let here = if home { p.groups.iter().find(|x| x.id == g.id) } else { p.groups.iter().find(|x| x.name == g.name && alike(&x.pre, &g.pre) && alike(&x.post, &g.post) && alike_fx(&x.fx, &g.fx)) };
        let id = match here {
            Some(x) => x.id,
            None => {
                let id = p.new_id();
                let [pre, post] = [&g.pre, &g.post].map(|x| x.as_ref().map(|x| Arc::new(fresh_grade(p, x))));
                let versions = g.versions.iter().map(|v| GroupVersion { name: v.name.clone(), pre: v.pre.as_ref().map(|x| Arc::new(fresh_grade(p, x))), post: v.post.as_ref().map(|x| Arc::new(fresh_grade(p, x))) }).collect();
                let mut fx = g.fx.clone();
                fx.iter_mut().for_each(|e| fresh_fx(p, e));
                p.groups.push(GradeGroup { id, name: g.name, pre, post, versions, version: g.version, fx, white: g.white, by_ai: g.by_ai });
                id
            }
        };
        groups.insert(g.id, id);
    }
    let to = |c: &mut Clip| -> Result<()> {
        c.group = groups.get(&c.group).copied().unwrap_or(0);
        if c.media != 0 {
            c.media = *media.get(&c.media).with_context(|| format!("the clipboard lacks the media of '{}'", c.name))?;
        }
        // a picture that did not come along is none
        crate::transition::map_pictures(c, &mut |i| media.get(&i).copied());
        if c.sequence != 0 {
            c.sequence = *seqs.get(&c.sequence).with_context(|| format!("the clipboard lacks the timeline of '{}'", c.name))?;
        }
        if crate::samples::has(&c.afx) {
            crate::samples::renamed(&mut c.afx, &mut |i| media.get(&i).copied(), &mut |i| seqs.get(&i).copied());
        }
        for t in &mut c.takes {
            // a take whose source was removed stays one
            t.media = media.get(&t.media).copied().unwrap_or(0);
            t.sequence = seqs.get(&t.sequence).copied().unwrap_or(0);
        }
        let comp = |id: &mut Id| -> Result<()> {
            if *id != 0 {
                *id = *comps.get(id).with_context(|| format!("the clipboard lacks the composition of '{}'", c.name))?;
            }
            Ok(())
        };
        comp(&mut c.comp)?;
        c.head.iter_mut().chain(&mut c.tail).try_for_each(|t| comp(&mut t.comp))?;
        c.fx.iter_mut().try_for_each(|f| comp(&mut f.comp))
    };
    for g in new_comps {
        let id = comps[&g.id];
        let mut g = fresh_comp(p, &g);
        fn follow(g: &mut Comp, media: &HashMap<Id, Id>, seqs: &HashMap<Id, Id>) {
            for n in g.made.iter_mut().flat_map(|m| Arc::make_mut(m)) {
                n.media = media.get(&n.media).copied().unwrap_or(0);
                n.sequence = seqs.get(&n.sequence).copied().unwrap_or(0);
            }
            for n in &mut g.nodes {
                n.media = media.get(&n.media).copied().unwrap_or(0);
                n.sequence = seqs.get(&n.sequence).copied().unwrap_or(0);
                if let Some(i) = &mut n.inner {
                    follow(Arc::make_mut(i), media, seqs);
                }
            }
        }
        follow(&mut g, &media, &seqs);
        (g.id, g.bin) = (id, 0);
        p.comps.insert(id, Arc::new(g));
    }
    for mut s in new {
        s.id = seqs[&s.id];
        s.bin = 0;
        s.grade = s.grade.map(|g| Arc::new(fresh_grade(p, &g)));
        s.markers.iter_mut().for_each(|m| m.id = p.new_id());
        s.master_fx.iter_mut().for_each(|e| e.id = p.new_id());
        s.picture_fx_mut().for_each(|e| fresh_fx(p, e));
        crate::mixing::fresh(p, &mut s);
        let before: Vec<ClipRef> = s.tracks().flat_map(|t| &t.clips).cloned().collect();
        let mut now = HashMap::new();
        for t in s.tracks_mut().map(Arc::make_mut) {
            let was = std::mem::replace(&mut t.id, p.new_id());
            now.insert(was, t.id);
            t.afx.iter_mut().for_each(|e| e.id = p.new_id());
            for c in t.clips.iter_mut().map(Arc::make_mut) {
                to(c)?;
                fresh_ids(p, c);
            }
        }
        crate::duck::follow(&mut s, &now);
        let clips = s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs).flat_map(|t| &mut Arc::make_mut(t).clips).map(Arc::make_mut);
        fresh_links(p, clips);
        crate::links::follow_timeline(&before, &mut s);
        p.sequences.insert(s.id, Arc::new(s));
    }
    for i in &mut load.clips {
        to(&mut i.clip)?;
        if i.clip.kind == ClipKind::Multicam {
            let angles = p.seq(i.clip.sequence).map_or(0, |s| s.list(i.track).len());
            i.clip.angle = i.clip.angle.min(angles.saturating_sub(1) as u32);
        }
    }
    Ok(())
}

impl Ed<'_> {
    /// Destination track of a pasted clip, created when it lies above the last one.
    fn paste_track(&mut self, i: &Item, offset: i32) -> Result<Tr> {
        let at = i.index as i64 + offset as i64;
        ensure!((0..=200).contains(&at), "pasting here would need {} track {}", format!("{:?}", i.track).to_lowercase(), at + 1);
        while self.s.list(i.track).len() <= at as usize {
            self.new_track(i.track, None, "")?;
        }
        Ok(Tr(i.track, at as usize))
    }
}
/// Pastes at t keeping relative times and track layout (shifted by d_track). Overwrite, Insert, Append (behind the destination
/// tracks) and PlaceOnTop (the lowest higher tracks where everything is free) are possible. Returns the new clips.
pub fn paste_clips(p: &mut Project, seq: Id, payload: &Value, t: Time, mode: PlaceMode, d_track: i32) -> Result<Vec<Id>> {
    let mut load = Payload::parse(payload, p)?;
    all_or_nothing(p, |p| {
        import(p, &mut load)?;
        for c in load.clips.iter().map(|i| &i.clip) {
            for t in crate::comp::timelines_of(p, c) {
                ensure!(!nests(p, t, seq), "'{}' cannot be pasted here: the timeline would contain itself", c.name);
                check_nesting(p, seq, nested_below(p, t), &c.name)?;
            }
        }
        paste(p, seq, load, t, mode, d_track)
    })
}
fn paste(p: &mut Project, seq: Id, mut load: Payload, t: Time, mode: PlaceMode, d_track: i32) -> Result<Vec<Id>> {
    tx(p, seq, |e| {
        ensure!(t.0 >= 0, "cannot paste before the start of the timeline");
        ensure!(
            matches!(mode, PlaceMode::Overwrite | PlaceMode::Insert | PlaceMode::Append | PlaceMode::PlaceOnTop),
            "clips can be pasted by overwrite, insert, append or place on top"
        );
        let fd = e.fd();
        ensure!(load.lead.0 >= 0 && load.lead.0 < i64::MAX / 8 && load.span.0 >= 0 && load.span.0 < i64::MAX / 8, "damaged clipboard: an impossible range");
        if mode != PlaceMode::Append {
            load.clips.iter_mut().for_each(|i| i.clip.start += load.lead);
        }
        load.clips.sort_by_key(|i| (i.track as u8, i.index, i.clip.start));
        let apart = load.clips.windows(2).all(|w| (w[0].track, w[0].index) != (w[1].track, w[1].index) || w[0].clip.end() <= w[1].clip.start);
        ensure!(apart, "damaged clipboard: overlapping clips");
        // on this timeline's frame grid
        let mut short: Vec<String> = vec![];
        for i in &mut load.clips {
            ensure!(
                i.clip.start.0 >= 0 && i.clip.dur.0 > 0 && i.clip.end().0 < i64::MAX / 8,
                "damaged clipboard: '{}' has an impossible time",
                i.clip.name
            );
            let (a, b, dur) = (e.snap(i.clip.start), e.snap(i.clip.end()), i.clip.dur);
            (i.clip.start, i.clip.dur) = (a, (b - a).max(fd));
            if b <= a {
                short.push(i.clip.name.clone())
            }
            let src = Src::of(e.p, &i.clip, Some(i.track));
            if i.clip.has_source() && src.end.is_some_and(|end| i.clip.source_range().1 > end + SLOP) {
                if i.track == TrackKind::Audio {
                    // sound between frames is as long as its media
                    i.clip.dur = dur
                } else if i.clip.dur > fd {
                    i.clip.dur -= fd
                }
            }
        }
        for w in load.clips.windows(2) {
            // (only a clip that has to be made as long as a frame reaches into the next one)
            ensure!(
                (w[0].track, w[0].index) != (w[1].track, w[1].index) || w[0].clip.end() <= w[1].clip.start,
                "{} shorter than a frame of this timeline ({:.6} s at {} frames a second), and '{}' begins within that frame: leave them out, make them longer where they come from, or paste into a timeline of a higher rate",
                match &short[..] {
                    [one] => format!("'{one}' is"),
                    v => format!("{} clips are ('{}' is the first)", v.len(), v.first().map_or("", |s| s)),
                },
                fd.secs(),
                e.s.rate,
                w[1].clip.name
            );
        }
        let span = load.clips.iter().map(|i| i.clip.end()).max().unwrap_or_default().max(e.snap(load.span));
        let mut to = vec![];
        if mode == PlaceMode::PlaceOnTop {
            // the smallest extra offset per kind at which every clip lands on free space
            let at = e.snap(t);
            for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
                let items: Vec<&Item> = load.clips.iter().filter(|i| i.track == k).collect();
                let ok = |d: i32| {
                    items.iter().all(|i| {
                        let x = i.index as i64 + d as i64;
                        x >= 0
                            && e.s
                                .list(k)
                                .get(x as usize)
                                .is_none_or(|t| !t.locked && e.is_free(Tr(k, x as usize), at + i.clip.start, at + i.clip.end()))
                    })
                };
                let d = (d_track..d_track + 300).find(|d| ok(*d)).context("no free tracks")?;
                for i in items.into_iter().cloned().collect::<Vec<_>>() {
                    to.push(e.paste_track(&i, d)?);
                }
            }
        } else {
            for i in load.clips.clone() {
                to.push(e.paste_track(&i, d_track)?);
            }
        }
        let mut tracks = to.clone();
        tracks.sort_by_key(|t| (t.0 as u8, t.1));
        tracks.dedup();
        for tr in &tracks {
            e.unlocked(*tr)?;
        }
        let at = if mode == PlaceMode::Append {
            // (captions limit nothing: the pictures and sounds that they come with are appended to pictures and sounds)
            let text = tracks.iter().all(|tr| tr.0 == TrackKind::Subtitle);
            e.s.rate.from_frame(e.s.rate.to_frame(tracks.iter().filter(|tr| text || tr.0 != TrackKind::Subtitle).map(|tr| e.t(*tr).end()).max().unwrap_or_default() + fd - Time(1)))
        } else {
            e.snap(t)
        };
        if mode == PlaceMode::Append {
            // a caption that has no room behind the pictures goes to a track beside it
            let taken = |e: &Ed, tr: Tr, i: &Item| !e.is_free(tr, at + i.clip.start, at + i.clip.end());
            for tr in tracks.iter().filter(|t| t.0 == TrackKind::Subtitle && tracks.iter().any(|x| x.0 != t.0)) {
                let over: Vec<usize> = (0..to.len()).filter(|n| to[*n] == *tr && taken(e, *tr, &load.clips[*n])).collect();
                if over.is_empty() {
                    continue;
                }
                let free = |e: &Ed, n: usize| !to.contains(&Tr(tr.0, n)) && !e.s.list(tr.0)[n].locked && over.iter().all(|x| !taken(e, Tr(tr.0, n), &load.clips[*x]));
                let n = match (0..e.s.list(tr.0).len()).find(|n| free(e, *n)) {
                    Some(n) => n,
                    None => {
                        e.new_track(tr.0, None, "")?;
                        e.s.list(tr.0).len() - 1
                    }
                };
                over.iter().for_each(|x| to[*x] = Tr(tr.0, n))
            }
        }
        let mut clips: Vec<(Tr, Clip)> = to.into_iter().zip(load.clips.drain(..).map(|i| i.clip)).collect();
        fresh_links(e.p, clips.iter_mut().map(|x| &mut x.1));
        let here = (e.s.width, e.s.height);
        let mut met = Met::new(e.p, load.frame.unwrap_or(here), &e.s, clips.iter().map(|x| &x.1));
        for (tr, c) in &mut clips {
            fresh_ids(e.p, c);
            if tr.0 != TrackKind::Audio {
                met.clip(e.p, c)
            }
            c.start += at;
            let bad = clip_errors(e.p, &e.s, tr.0, c);
            ensure!(bad.is_empty(), "damaged clipboard: {}", bad.join("; "));
        }
        match mode {
            PlaceMode::Insert => {
                let own = e.insert_points(&tracks, at);
                e.open_time(at, span, &own)?;
            }
            PlaceMode::Overwrite => {
                e.beside_connected(&mut clips, Time::ZERO)?;
                clips.iter().for_each(|(tr, c)| e.carve(*tr, c.start, c.end()));
                e.relink();
            }
            _ => {}
        }
        met.told(seq);
        Ok(clips.into_iter().map(|(tr, c)| e.put(tr, c)).collect())
    })
}

/// Puts attributes of the first copied video (audio) clip onto the given video (audio) clips. Keyframes keep their distance from the
/// clip's head; speed keeps durations.
pub fn paste_attributes(p: &mut Project, seq: Id, payload: &Value, clips: &[Id], what: &PasteAttrs) -> Result<()> {
    let load = Payload::parse(payload, p)?;
    let (video, mut audio) = (load.picture(p, seq, clips), load.first(true));
    // (the numbers of another project say nothing here: what a file holds does)
    if load.project != p.uuid && let Some(c) = &mut audio {
        crate::samples::renamed(&mut c.afx, &mut |_| None, &mut |_| None);
    }
    all_or_nothing(p, |p| {
        let retime = apply(p, seq, &video, &audio, clips, what)?;
        for (id, speed, reverse) in retime {
            super::set_speed(p, seq, id, speed, reverse, false, true, false)?;
        }
        Ok(())
    })
}
/// Everything but speed; returns the clips to retime.
pub(super) fn apply(
    p: &mut Project,
    seq: Id,
    video: &Option<Clip>,
    audio: &Option<Clip>,
    clips: &[Id],
    what: &PasteAttrs,
) -> Result<Vec<(Id, f64, bool)>> {
    let mut retime = vec![];
    in_place(p, seq, |e| {
        let mut hit = false;
        for s in e.select(clips, false)? {
            let sound = s.tr.0 == TrackKind::Audio;
            let Some(from) = (if sound { audio } else { video }) else { continue };
            hit = true;
            crate::copies::onto(&from.by_ai, s.id);
            let to = e.c(s.tr, s.i).clone();
            let shift = to.key_origin - from.key_origin;
            let keyed = |p: &ParamSet| {
                let mut p = p.clone();
                p.map_key_times(|t| t + shift);
                p
            };
            let mut n = to.clone();
            let mut fx = |l: &[Effect]| -> Vec<Effect> {
                l.iter()
                    .map(|x| {
                        let mut x = super::kept::later(x, shift);
                        fresh_fx(e.p, &mut x);
                        x
                    })
                    .collect()
            };
            if sound {
                if what.audio {
                    (n.audio, n.channel_mode, n.channel_order) = (keyed(&from.audio), from.channel_mode, from.channel_order.clone());
                }
                if what.afx {
                    n.afx = fx(&from.afx);
                }
            } else {
                if what.transform {
                    n.video = keyed(&from.video);
                }
                if what.fx {
                    n.fx = fx(&from.fx);
                }
                if what.grade || what.pipeline {
                    let pipe = |c: &Clip| c.grade.as_ref().map(|g| g.pipeline.clone()).unwrap_or_default();
                    let pipeline = pipe(if what.pipeline { from } else { &to });
                    let nodes = if what.grade { &from.grade } else { &to.grade };
                    let mut g = nodes.as_ref().map(|g| if what.grade { fresh_grade(e.p, &super::without_covers(g)) } else { fresh_grade(e.p, g) }).unwrap_or_default();
                    if what.grade {
                        g.nodes.iter_mut().for_each(|x| *x = node_later(x, shift));
                        // (what covers somebody in the clip stays)
                        if let Some(own) = &to.grade {
                            super::keep_covers(&mut g, own)
                        }
                    }
                    g.pipeline = pipeline;
                    n.grade = (g != Grade::default()).then(|| Arc::new(g));
                }
                if what.title_style && from.kind == ClipKind::Title && to.kind == ClipKind::Title {
                    n.gen_params = keyed(&from.gen_params);
                    n.gen_params.set_text("text", to.gen_params.text("text"));
                }
            }
            let footage = |c: &Clip| c.has_source() && Src::of(e.p, c, Some(s.tr.0)).end.is_some();
            if what.speed && footage(from) && footage(&to) && (from.speed, from.reverse) != (to.speed, to.reverse) {
                retime.push((s.id, from.speed, from.reverse));
            }
            if n != to {
                e.tm(s.tr).clips[s.i] = Arc::new(n);
            }
        }
        ensure!(hit, "the copied clips have no {} to take attributes from", if video.is_some() { "audio" } else { "video" });
        Ok(())
    })?;
    Ok(retime)
}
