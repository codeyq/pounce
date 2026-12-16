//! From what a document describes to a valid project: media resolved, times on the frame grid, no overlaps, transitions that fit, fresh ids.
//! Readers only fill drafts; inside a draft `Clip::media` is a source handle, `Clip::sequence` a draft handle and `Clip::link` any group number.
use crate::exact::{LIMIT, SPEEDS, align_of, within};
use crate::ids::*;
use crate::media::{Resolution, Source, Sources, reel_names};
use crate::notes::Notes;
use crate::transitions;
use crate::{ImportOptions, ImportReport};
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// A transition over the cut at `at`, reaching `before` and `after` it.
#[derive(Clone, Debug)]
pub(crate) struct Cut {
    pub at: Time,
    pub before: Time,
    pub after: Time,
    pub tr: Transition,
    /// Its length and place are those of `tr` to the tick (Pounce said them beside units that have no place for them).
    pub told: bool,
}
/// Until the tracks of a timeline have ids, one is named by its place among those of sound, from here on.
pub(crate) const PLACE: Id = 1 << 52;
#[derive(Clone, Debug, Default)]
pub(crate) struct TrackDraft {
    /// Settings; its clip list stays empty.
    pub track: Track,
    pub clips: Vec<Clip>,
    pub cuts: Vec<Cut>,
    /// Samples a second that its cuts lie on (sound); 0: they lie on frames.
    pub samples: u32,
}
impl TrackDraft {
    pub fn new(kind: TrackKind, name: &str) -> Self {
        TrackDraft { track: Track { kind, name: name.into(), ..Default::default() }, ..Default::default() }
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    /// Settings; its track lists stay empty.
    pub seq: Sequence,
    /// Bottom to top.
    pub video: Vec<TrackDraft>,
    pub audio: Vec<TrackDraft>,
    pub subs: Vec<TrackDraft>,
    /// Asked for by the document itself, not only nested in another timeline.
    pub main: bool,
}
impl Draft {
    pub fn tracks_mut(&mut self) -> impl Iterator<Item = &mut TrackDraft> {
        self.video.iter_mut().chain(&mut self.audio).chain(&mut self.subs)
    }
}

/// Everything read from one document.
pub(crate) struct Import<'a> {
    pub opts: &'a ImportOptions<'a>,
    pub notes: Notes,
    pub sources: Sources,
    drafts: Vec<Draft>,
    /// Frame rate for documents that do not state one.
    pub rate: FrameRate,
    /// That is what a person chose for the project, not what it began with.
    pub chosen: bool,
    /// How media of the project count their frames, by the names and reels that a document may call them; None where several of that name count otherwise.
    pub counts: HashMap<String, Option<FrameRate>>,
    pub size: (u32, u32),
    /// Where the media of a draft may be looked for.
    pub places: crate::jianying::Places,
}
/// A name as documents of other applications write it.
pub(crate) fn called(s: &str) -> String {
    file_stem(file_name(&s.replace('\\', "/"))).to_lowercase()
}
impl<'a> Import<'a> {
    pub fn new(p: &Project, opts: &'a ImportOptions<'a>) -> Self {
        let rate = opts.rate.filter(|r| sane_rate(*r)).unwrap_or(p.default_rate);
        let mut counts: HashMap<String, Option<FrameRate>> = HashMap::new();
        for m in p.media.values().filter(|m| !m.info.is_still()) {
            let Some(r) = m.info.video.first().map(|v| m.info.tc_rate.unwrap_or(v.rate)).filter(|r| sane_rate(*r)) else { continue };
            let names = [called(&m.name), called(&m.path)].into_iter().filter(|n| !n.is_empty()).chain(reel_names(m));
            for n in names {
                let held = counts.entry(n).or_insert(Some(r));
                *held = held.filter(|h| *h == r)
            }
        }
        let chosen = p.default_chosen || opts.rate.is_some();
        Import { opts, notes: Notes::default(), sources: Sources::default(), drafts: vec![], rate, chosen, counts, size: (p.default_w, p.default_h), places: Default::default() }
    }
    pub fn source(&mut self, s: Source) -> Id {
        self.sources.add(s)
    }
    /// Handle of a draft that is filled later with `set`.
    pub fn reserve(&mut self) -> Id {
        self.drafts.push(Draft::default());
        self.drafts.len() as Id
    }
    pub fn set(&mut self, handle: Id, d: Draft) {
        if let Some(slot) = (handle as usize).checked_sub(1).and_then(|i| self.drafts.get_mut(i)) {
            *slot = d;
        }
    }
    pub fn mark_main(&mut self, handle: Id) {
        if let Some(d) = (handle as usize).checked_sub(1).and_then(|i| self.drafts.get_mut(i)) {
            d.main = true;
        }
    }
    pub fn draft(&mut self, d: Draft) -> Id {
        let h = self.reserve();
        self.set(h, d);
        h
    }
    pub fn finish(mut self, p: &mut Project) -> Result<ImportReport> {
        break_cycles(&mut self.drafts, &mut self.notes);
        let res = std::mem::take(&mut self.sources).resolve(p, self.opts, &mut self.notes);
        let ids: Vec<Id> = self.drafts.iter().map(|_| p.new_id()).collect();
        let mut report = ImportReport::default();
        for (d, &id) in std::mem::take(&mut self.drafts).into_iter().zip(&ids) {
            if d.main {
                report.sequences.push(id);
            }
            let seq = Commit { p, res: &res, ids: &ids, notes: &mut self.notes, rate: FrameRate::default(), samples: 0 }.sequence(
                d,
                id,
                self.opts.bin,
                self.size,
            );
            p.add_sequence(exactly(seq));
        }
        (report.media_created, report.unresolved) = (res.created, res.unresolved);
        if self.places.files > 0 {
            self.notes.add_many(crate::Outcome::Assumed, "media outside of the folder of the draft: not looked for", self.places.files, self.places.outside.first().map_or("", String::as_str));
            report.outside = self.places.outside.into_iter().collect();
        }
        report.warnings = self.notes.into_vec();
        Ok(report)
    }
}
/// What a clip says of its place to the tick (AAF: `Pounce Place`).
pub(crate) const PLACED: &str = "pounce place";
/// A transition at the head of a clip that a document had no room for at all (AAF: `Pounce Head`).
pub(crate) const HEADED: &str = "pounce head";
/// Clips whose place was said to the tick (a sound written in units it does not lie on) are there, where it agrees with the units to a millisecond;
/// fades are no longer than the clip.
fn exactly(mut s: Sequence) -> Sequence {
    let near = |a: Time, b: Time| (a - b).abs() <= Time::SECOND / 1000;
    for t in s.audio.iter_mut() {
        if !t.clips.iter().any(|c| c.others.as_ref().is_some_and(|o| o.get(PLACED).is_some() || o.get(HEADED).is_some())) {
            continue;
        }
        let clips = &mut std::sync::Arc::make_mut(t).clips;
        // (where each would be; one is moved only where it then lies between its neighbours as they are then)
        let want: Vec<Option<(Time, Time, Time)>> = clips
            .iter()
            .map(|c| {
                let v = c.others.as_ref().and_then(|o| o.get(PLACED))?;
                let at = |k: &str| v.get(k).and_then(|x| x.as_i64()).map(Time);
                let (a, b, src) = (at("start")?, at("end")?, at("src")?);
                (b > a && near(a, c.start) && near(b, c.end())).then_some((a, b, src))
            })
            .collect();
        let heads: Vec<Option<Transition>> = clips.iter().map(|c| c.others.as_ref().and_then(|o| o.get(HEADED)).and_then(|v| {
            let mut tr: Transition = serde_json::from_value(serde_json::json!({"type": v.get("type")?, "params": v.get("params")?})).ok()?;
            (tr.dur, tr.align) = (Time(v.get("dur")?.as_i64()?), v.get("align")?.as_f64()? as f32);
            (tr.dur.0 > 0 && (0.0..=1.0).contains(&tr.align) && transitions::exists(&tr.kind)).then_some(tr)
        })).collect();
        for x in clips.iter_mut().filter(|c| c.others.as_ref().is_some_and(|o| o.get(PLACED).is_some() || o.get(HEADED).is_some())) {
            std::sync::Arc::make_mut(x).others = None
        }
        // (in passes: one whose neighbour moves first may follow it)
        let mut done = vec![false; clips.len()];
        for _ in 0..3 {
            for i in 0..clips.len() {
                let Some((a, b, src)) = want[i].filter(|_| !done[i]) else { continue };
                let before = i.checked_sub(1).map_or(Time(i64::MIN), |k| clips[k].end());
                let after = clips.get(i + 1).map_or(Time(i64::MAX), |n| n.start);
                if a < before || b > after {
                    continue;
                }
                done[i] = true;
                let x = std::sync::Arc::make_mut(&mut clips[i]);
                // (the keys of its levels stay where they were on the timeline)
                x.key_origin = x.key_origin + (a - x.start);
                (x.start, x.dur, x.src_in) = (a, b - a, src.max(Time::ZERO));
                x.fade_in = x.fade_in.min(x.dur);
                x.fade_out = x.fade_out.min(x.dur - x.fade_in);
            }
        }
        for (i, h) in heads.into_iter().enumerate() {
            let touches = i > 0 && clips[i - 1].end() == clips[i].start;
            if let Some(h) = h.filter(|_| touches && clips[i].head.is_none()) {
                std::sync::Arc::make_mut(&mut clips[i]).head = Some(h)
            }
        }
    }
    s
}
pub(crate) fn sane_rate(r: FrameRate) -> bool {
    r.num > 0 && r.den > 0 && (1.0..=1000.0).contains(&r.fps())
}
/// The rate a timeline can have: its frames are whole flicks. Otherwise the nearest standard rate.
fn timeline_rate(r: FrameRate) -> Option<FrameRate> {
    let whole = |r: FrameRate| (FLICKS as i128 * r.den as i128) % r.num as i128 == 0;
    let standard = || {
        let all = [24, 25, 30, 48, 50, 60, 100, 120, 240].into_iter().flat_map(|n| [FrameRate::new(n, 1), FrameRate::new(n * 1000, 1001)]);
        all.min_by(|a, b| (a.fps() - r.fps()).abs().total_cmp(&(b.fps() - r.fps()).abs()))
    };
    sane_rate(r).then_some(r).filter(|r| whole(*r)).or_else(|| standard().filter(|_| sane_rate(r)))
}

/// A timeline must not contain itself: the clip that would close the circle is removed.
fn break_cycles(drafts: &mut [Draft], notes: &mut Notes) {
    let mut state = vec![0u8; drafts.len()];
    for root in 0..drafts.len() {
        // iterative depth-first search: (draft, its nested drafts still to visit)
        let mut stack: Vec<(usize, Vec<usize>)> = vec![];
        if state[root] == 0 {
            state[root] = 1;
            stack.push((root, nested(&drafts[root])));
        }
        while let Some((at, todo)) = stack.last_mut() {
            let at = *at;
            match todo.pop() {
                None => {
                    state[at] = 2;
                    stack.pop();
                }
                Some(n) if n >= drafts.len() => {}
                Some(n) if state[n] == 0 => {
                    state[n] = 1;
                    stack.push((n, nested(&drafts[n])));
                }
                Some(n) if state[n] == 1 => {
                    let d = &mut drafts[at];
                    let name = d.seq.name.clone();
                    for t in d.tracks_mut() {
                        t.clips.retain(|c| !(c.is_nested() && c.sequence as usize == n + 1));
                    }
                    notes.repaired("a timeline contains itself: that clip was removed", name);
                }
                Some(_) => {}
            }
        }
    }
}
fn nested(d: &Draft) -> Vec<usize> {
    let set: HashSet<usize> = [&d.video, &d.audio, &d.subs]
        .into_iter()
        .flatten()
        .flat_map(|t| &t.clips)
        .filter(|c| c.is_nested())
        .filter_map(|c| (c.sequence as usize).checked_sub(1))
        .collect();
    let mut v: Vec<usize> = set.into_iter().collect();
    v.sort_unstable();
    v
}

/// Overlapping clips of one track go to at most this many extra tracks.
const MAX_LAYERS: usize = 32;
const MAX_TRACKS: usize = 256;
/// Source times reach further than the timeline by the fastest speed.
const SOURCE_LIMIT: Time = Time(1_000_000_000_000_000_000);

struct Commit<'a> {
    p: &'a mut Project,
    res: &'a Resolution,
    ids: &'a [Id],
    notes: &'a mut Notes,
    rate: FrameRate,
    /// Samples a second that cuts of the track lie on; 0: frames.
    samples: u32,
}
impl Commit<'_> {
    fn sequence(&mut self, d: Draft, id: Id, bin: Id, size: (u32, u32)) -> Sequence {
        let Draft { mut seq, video, audio, subs, .. } = d;
        seq.id = id;
        seq.bin = bin;
        let rate = timeline_rate(seq.rate).or_else(|| timeline_rate(self.p.default_rate)).unwrap_or_default();
        if rate != seq.rate {
            self.notes.repaired(
                "a frame rate no timeline can have: the nearest standard rate is used",
                format!("{}: {}/{} → {rate}", seq.name, seq.rate.num, seq.rate.den),
            );
            seq.rate = rate;
        }
        if !(16..=16384).contains(&seq.width) || !(16..=16384).contains(&seq.height) {
            self.notes.repaired("frame size out of range: the project size is used", format!("{} {}×{}", seq.name, seq.width, seq.height));
            (seq.width, seq.height) = size;
        } else if seq.width % 2 + seq.height % 2 > 0 {
            self.notes.repaired("frame size is odd: the even size below it is used", format!("{} {}×{}", seq.name, seq.width, seq.height));
            (seq.width, seq.height) = (seq.width & !1, seq.height & !1);
        }
        if !(8_000..=768_000).contains(&seq.sample_rate) {
            seq.sample_rate = 48_000;
        }
        self.rate = seq.rate;
        seq.start_tc = self.rate.snap(seq.start_tc);
        // a link needs two ends
        let mut ends: BTreeMap<Id, usize> = BTreeMap::new();
        for c in [&video, &audio, &subs].into_iter().flatten().flat_map(|t| &t.clips) {
            *ends.entry(c.link).or_default() += 1;
        }
        let links: HashMap<Id, Id> = ends.into_iter().filter(|(l, n)| *l != 0 && *n > 1).map(|(l, _)| (l, self.p.new_id())).collect();
        seq.video = self.tracks(video, TrackKind::Video, &links).0;
        let (tracks, places) = self.tracks(audio, TrackKind::Audio, &links);
        seq.audio = tracks;
        pn_model::duck::follow(&mut seq, &places);
        for t in &mut seq.audio {
            if pn_model::duck::source(&t.audio).is_some_and(|of| of >= PLACE) {
                self.notes.dropped("what a track ducks under", &t.name);
                pn_model::duck::set_source(&mut Arc::make_mut(t).audio, None)
            }
            for k in [pn_model::duck::GATE_KEY, pn_model::duck::COMP_KEY] {
                if pn_model::duck::named(&t.audio, k).is_some_and(|of| of >= PLACE) {
                    self.notes.dropped("what a gate or compressor listens to", &t.name);
                    pn_model::duck::set_named(&mut Arc::make_mut(t).audio, k, None)
                }
            }
        }
        seq.subs = self.tracks(subs, TrackKind::Subtitle, &links).0;
        if seq.video.is_empty() && seq.audio.is_empty() {
            seq.video.push(Arc::new(Track { id: self.p.new_id(), name: "V1".into(), ..Default::default() }));
        }
        self.sound_markers(&mut seq.markers, &seq.name, true);
        renumber_markers(self.p, &mut seq.markers);
        seq.markers.sort_by_key(|m| (m.t, m.id));
        self.sound_keys([&mut seq.master].into_iter().chain(seq.master_fx.iter_mut().map(|e| &mut e.params)), &seq.name);
        renumber_effects(self.p, &mut seq.master_fx);
        if let Some(g) = seq.grade.as_mut() {
            self.sound_keys(grade_params(Arc::make_mut(g)), &seq.name);
            renumber_grade(self.p, Arc::make_mut(g));
        }
        seq
    }
    /// Keyframes at times that no clip reaches.
    fn sound_keys<'s>(&mut self, sets: impl IntoIterator<Item = &'s mut ParamSet>, at: &str) {
        for s in sets {
            let far = |p: &ParamValue| p.keys.iter().flat_map(|k| k.iter()).any(|k| !within(k.t, LIMIT));
            if s.iter().any(far) {
                self.notes.repaired("keyframes at impossible times: moved", at);
                s.retime_keys(|t| t.clamp(-LIMIT, LIMIT), false);
            }
        }
    }
    fn sound_markers(&mut self, list: &mut Vec<Marker>, at: &str, timeline: bool) {
        let before = list.len();
        list.retain(|m| within(m.t, LIMIT) && (!timeline || m.t.0 >= 0) && (Time::ZERO..=LIMIT).contains(&m.dur));
        if list.len() < before {
            self.notes.dropped("markers outside of the timeline", at);
        }
        for m in list.iter_mut().filter(|m| m.chapter.is_some()) {
            if !timeline {
                self.notes.dropped("chapters on clips: they are markers", &m.name);
            }
            m.chapter = m.chapter.take().filter(|_| timeline).map(|c| Box::new(Chapter { thumb: c.thumb.clamp(-LIMIT, LIMIT), ..*c }));
        }
    }
    /// The tracks of one kind, and where each that was drafted came to (its first, where it became several).
    fn tracks(&mut self, list: Vec<TrackDraft>, kind: TrackKind, links: &HashMap<Id, Id>) -> (Vec<TrackRef>, HashMap<Id, Id>) {
        let mut out: Vec<TrackRef> = vec![];
        let mut places = HashMap::new();
        for (place, TrackDraft { mut track, clips, cuts, samples }) in list.into_iter().enumerate() {
            track.kind = kind;
            self.samples = if kind == TrackKind::Audio { samples } else { 0 };
            let placed: Vec<Clip> = clips.into_iter().filter_map(|c| self.clip(c, links)).collect();
            let mut layers = self.layers(placed, &track.name);
            self.attach(&mut layers, cuts, kind == TrackKind::Audio);
            for (i, mut clips) in layers.into_iter().enumerate() {
                if out.len() >= MAX_TRACKS {
                    self.notes.dropped("more than 256 tracks of one kind", &track.name);
                    return (out, places);
                }
                self.fit_transitions(&mut clips, kind == TrackKind::Audio);
                let mut t = track.clone();
                t.id = self.p.new_id();
                if i == 0 {
                    places.insert(PLACE + place as Id, t.id);
                }
                if i > 0 && !t.name.is_empty() {
                    t.name = format!("{} ({})", t.name, i + 1);
                }
                self.sound_keys([&mut t.audio, &mut t.style].into_iter().chain(t.afx.iter_mut().map(|e| &mut e.params)), &t.name);
                renumber_effects(self.p, &mut t.afx);
                for c in &mut clips {
                    renumber_clip(self.p, c);
                }
                t.clips = clips.into_iter().map(Arc::new).collect();
                out.push(Arc::new(t));
            }
        }
        for (i, t) in out.iter_mut().enumerate() {
            if t.name.is_empty() {
                let letter = match kind {
                    TrackKind::Video => 'V',
                    TrackKind::Audio => 'A',
                    TrackKind::Subtitle => 'S',
                };
                Arc::make_mut(t).name = format!("{letter}{}", i + 1);
            }
        }
        (out, places)
    }
    /// References, frame grid and value ranges of one clip.
    fn clip(&mut self, mut c: Clip, links: &HashMap<Id, Id>) -> Option<Clip> {
        let near = within(c.start, LIMIT) && within(c.dur, LIMIT) && c.dur.0 >= 0 && within(c.key_origin, LIMIT);
        if !near || !within(c.src_in, SOURCE_LIMIT) || !c.remap.iter().all(|r| within(r.src, SOURCE_LIMIT) && within(r.t, LIMIT)) {
            self.notes.dropped("a clip with impossible times", &c.name);
            return None;
        }
        let at = format!("'{}' at {}", c.name, c.start.clock());
        c.link = links.get(&c.link).copied().unwrap_or(0);
        if !c.speed.is_finite() || c.speed.abs() > *SPEEDS.end() {
            self.notes.repaired("speed out of range: set to the nearest possible", &at);
            c.speed = if c.speed.is_nan() { 1.0 } else { c.speed.signum() * SPEEDS.end() };
        }
        if c.speed.abs() < *SPEEDS.start() {
            (c.freeze, c.speed) = (true, 1.0);
        }
        if c.speed < 0.0 {
            (c.speed, c.reverse) = (-c.speed, !c.reverse);
        }
        c.remap.sort_by_key(|p| p.t);
        c.remap.dedup_by_key(|p| p.t);
        if c.remap.len() == 1 {
            c.remap.clear();
        }
        if here(&mut c) {
            self.notes.dropped("compositions and expressions that name objects of the project they were made in", &at);
        }
        match c.kind {
            ClipKind::Media => {
                let Some(f) = self.res.get(c.media) else {
                    self.notes.dropped("a clip without media", &at);
                    return None;
                };
                c.media = f.id;
                c.sequence = 0;
                c.src_in += f.shift;
                for r in &mut c.remap {
                    r.src += f.shift;
                }
            }
            ClipKind::Compound | ClipKind::Multicam => {
                let Some(&id) = (c.sequence as usize).checked_sub(1).and_then(|i| self.ids.get(i)) else {
                    self.notes.dropped("a clip whose timeline is missing", &at);
                    return None;
                };
                (c.sequence, c.media) = (id, 0);
            }
            _ => (c.sequence, c.media) = (0, 0),
        }
        self.snap(&mut c, &at)?;
        if c.src_in.0 < 0 {
            if c.src_in.0 < -(self.rate.frame_dur().0 / 2) {
                self.notes.repaired("source in point before the start of the media: moved to its start", &at);
            }
            c.src_in = Time::ZERO;
        }
        (c.fade_in, c.fade_out) = (c.fade_in.clamp(Time::ZERO, c.dur), c.fade_out.clamp(Time::ZERO, c.dur));
        if c.fade_in + c.fade_out > c.dur {
            self.notes.repaired("fades longer than the clip: shortened", &at);
            c.fade_out = c.dur - c.fade_in;
        }
        self.sound_keys(clip_params(&mut c), &at);
        self.sound_markers(&mut c.markers, &at, false);
        c.markers.sort_by_key(|m| m.t);
        Some(c)
    }
    /// The nearest place where a cut can be.
    fn grid(&self, t: Time) -> Time {
        if self.samples > 0 { pn_model::edit::on_sample(self.samples, t) } else { self.rate.snap(t) }
    }
    /// Start and end on frames; the source moves along, so pictures stay where they were.
    fn snap(&mut self, c: &mut Clip, at: &str) -> Option<()> {
        let (a, b) = (self.grid(c.start), self.grid(c.end()));
        if (a - c.start).abs().0 > 2 || (b - c.end()).abs().0 > 2 {
            self.notes.approximated("an edit between two frames: moved to the nearest frame", at);
        }
        self.trim_head(c, a - c.start);
        self.trim_tail(c, b - c.end());
        if c.start.0 < 0 && c.end().0 > 0 {
            self.notes.repaired("a clip starts before the timeline: its head was trimmed", at);
            let by = -c.start;
            self.trim_head(c, by);
        }
        if c.dur.0 <= 0 || c.start.0 < 0 {
            self.notes.dropped("a clip shorter than one frame or before the timeline", at);
            return None;
        }
        Some(())
    }
    /// Moves the head by `d` (either way) without moving the pictures.
    fn trim_head(&self, c: &mut Clip, d: Time) {
        if !c.freeze && !c.reverse && c.remap.is_empty() {
            c.src_in += d.mul_f64(c.speed);
        }
        c.start += d;
        c.dur -= d;
        c.key_origin += d;
    }
    fn trim_tail(&self, c: &mut Clip, d: Time) {
        if !c.freeze && c.reverse && c.remap.is_empty() {
            c.src_in -= d.mul_f64(c.speed);
        }
        c.dur += d;
    }
    /// Sorted, with overlapping clips moved to further layers.
    fn layers(&mut self, mut clips: Vec<Clip>, track: &str) -> Vec<Vec<Clip>> {
        clips.sort_by_key(|c| c.start);
        let mut layers: Vec<Vec<Clip>> = vec![vec![]];
        for c in clips {
            match layers.iter().position(|l| l.last().is_none_or(|p| p.end() <= c.start)) {
                Some(l) => layers[l].push(c),
                None if layers.len() < MAX_LAYERS => {
                    self.notes
                        .repaired("overlapping clips: moved to a track above", format!("'{}' on {track} at {}", c.name, c.start.clock()));
                    layers.push(vec![c]);
                }
                None => self.notes.dropped("too many clips overlap", format!("'{}' on {track} at {}", c.name, c.start.clock())),
            }
        }
        layers
    }
    /// Hands each transition to the clip whose head is at the cut, else to the one whose tail is.
    fn attach(&mut self, layers: &mut [Vec<Clip>], cuts: Vec<Cut>, audio: bool) {
        let mut heads: HashMap<Time, (usize, usize)> = HashMap::new();
        let mut tails: HashMap<Time, (usize, usize)> = HashMap::new();
        for (l, clips) in layers.iter().enumerate() {
            for (i, c) in clips.iter().enumerate() {
                heads.entry(c.start).or_insert((l, i));
                tails.entry(c.end()).or_insert((l, i));
            }
        }
        for cut in cuts {
            let at = self.grid(cut.at);
            let place = format!("{} at {}", cut.tr.kind, at.clock());
            let snap = |t: Time| if audio { t } else { self.rate.snap(t) };
            let (before, after) = if cut.told {
                let b = Time((cut.tr.dur.0 as f64 * cut.tr.align.clamp(0.0, 1.0) as f64).round() as i64);
                (b, cut.tr.dur - b)
            } else {
                (snap(cut.before.clamp(Time::ZERO, LIMIT)), snap(cut.after.clamp(Time::ZERO, LIMIT)))
            };
            let mut tr = cut.tr;
            tr.dur = before + after;
            if tr.dur.0 <= 0 {
                self.notes.dropped("a transition shorter than one frame", &place);
                continue;
            }
            if let Some(&(l, i)) = heads.get(&at) {
                let touches = i > 0 && layers[l][i - 1].end() == at;
                if !touches && before.0 > 0 && !self.grow_head(&mut layers[l], i, before) {
                    self.notes.approximated("a transition before its clip: starts at the clip instead", &place);
                }
                // an alignment that already means this placement is kept as it is
                if touches && !cut.told && (tr.dur.mul_f64(tr.align as f64) - before).abs().0 > 1000 {
                    tr.align = align_of(before, tr.dur);
                }
                layers[l][i].head = Some(tr);
            } else if let Some(&(l, i)) = tails.get(&at) {
                if after.0 > 0 && !self.grow_tail(&mut layers[l], i, after) {
                    self.notes.approximated("a transition after its clip: ends at the clip instead", &place);
                }
                layers[l][i].tail = Some(tr);
            } else {
                self.notes.dropped("a transition that is not at a cut", &place);
            }
        }
    }
    /// A transition from nothing shows the clip from its first frame on, so the clip starts where the transition does.
    fn grow_head(&self, clips: &mut [Clip], i: usize, by: Time) -> bool {
        let room = clips[i].start - if i > 0 { clips[i - 1].end() } else { Time::ZERO };
        let c = &mut clips[i];
        let handle = if c.has_source() && !c.freeze && !c.reverse && c.remap.is_empty() { c.src_in >= by.mul_f64(c.speed) } else { true };
        if room < by || !handle {
            return false;
        }
        self.trim_head(c, -by);
        true
    }
    fn grow_tail(&self, clips: &mut [Clip], i: usize, by: Time) -> bool {
        let room = clips.get(i + 1).map_or(Time::MAX, |n| n.start - clips[i].end());
        let c = &mut clips[i];
        if room < by || (c.reverse && c.src_in < by.mul_f64(c.speed)) {
            return false;
        }
        self.trim_tail(c, by);
        true
    }
    /// Known kinds, inside their clips, never two over the same frames.
    fn fit_transitions(&mut self, clips: &mut [Clip], audio: bool) {
        for i in 0..clips.len() {
            let at = format!("'{}' at {}", clips[i].name, clips[i].start.clock());
            for tr in [clips[i].head.clone(), clips[i].tail.clone()].into_iter().flatten() {
                if !transitions::exists(&tr.kind) {
                    self.notes.approximated("an unknown transition: a dissolve is used", format!("{} {at}", tr.kind));
                }
            }
            let fallback = if audio { transitions::AUDIO_FADE } else { transitions::DISSOLVE };
            let c = &mut clips[i];
            for tr in c.head.iter_mut().chain(&mut c.tail) {
                if !transitions::exists(&tr.kind) {
                    (tr.kind, tr.params) = (fallback.into(), ParamSet::default());
                }
                tr.align = if tr.align.is_finite() { tr.align.clamp(0.0, 1.0) } else { 0.5 };
            }
            let touches = i > 0 && clips[i - 1].end() == clips[i].start;
            // (of sound, two may meet inside a clip shorter than both, as the mixer plays them: three sounds at once)
            let free_before = if !touches { Time::ZERO } else if audio { clips[i - 1].dur } else { clips[i - 1].dur - reach_in(clips, i - 1) };
            let Some(tr) = clips[i].head.clone() else { continue };
            let want_before = if touches { tr.dur.mul_f64(tr.align as f64) } else { Time::ZERO };
            let (before, after) = (want_before.min(free_before), (tr.dur - want_before).min(clips[i].dur));
            let after = if touches { after } else { tr.dur.min(clips[i].dur) };
            if (before - want_before).abs().0 > 1000 || (before + after - tr.dur).abs().0 > 1000 {
                self.notes.approximated("a transition longer than its clips: shortened", &at);
                let dur = before + after;
                clips[i].head =
                    (dur.0 > 0).then(|| Transition { dur, align: if touches { align_of(before, dur) } else { tr.align }, ..tr });
            }
        }
        for i in 0..clips.len() {
            let free = clips[i].dur - reach_in(clips, i);
            if let Some(t) = clips[i].tail.as_mut().filter(|t| t.dur > free) {
                t.dur = free;
                self.notes.approximated("a transition longer than its clips: shortened", "");
            }
            if clips[i].tail.as_ref().is_some_and(|t| t.dur.0 <= 0) {
                clips[i].tail = None;
            }
        }
    }
}
/// Everything of a clip that can be animated.
fn clip_params(c: &mut Clip) -> impl Iterator<Item = &mut ParamSet> {
    let own = [&mut c.video, &mut c.audio, &mut c.gen_params].into_iter();
    let joins = c.head.iter_mut().chain(&mut c.tail).map(|t| &mut t.params);
    let effects = c.fx.iter_mut().chain(&mut c.afx).map(|e| &mut e.params);
    let grades = c.grade.iter_mut().chain(&mut c.versions).flat_map(|g| grade_params(Arc::make_mut(g)));
    own.chain(joins).chain(effects).chain(grades)
}
fn grade_params(g: &mut Grade) -> impl Iterator<Item = &mut ParamSet> {
    g.nodes.iter_mut().flat_map(|n| [&mut n.params].into_iter().chain(n.windows.iter_mut().map(|w| &mut w.params)))
}
/// How far the head transition of clip `i` reaches into it.
fn reach_in(clips: &[Clip], i: usize) -> Time {
    let touches = i > 0 && clips[i - 1].end() == clips[i].start;
    clips[i].head.as_ref().map_or(Time::ZERO, |t| if touches { t.dur - t.dur.mul_f64(t.align as f64) } else { t.dur }).min(clips[i].dur)
}

/// Takes away what means something in the project only that it was written by: graphs, and expressions (the values beside them stay).
fn here(c: &mut Clip) -> bool {
    let n = c.fx.len();
    c.fx.retain(|e| e.kind != "comp");
    let mut hit = n != c.fx.len() || c.comp != 0;
    c.comp = 0;
    for t in c.head.iter_mut().chain(&mut c.tail).filter(|t| t.comp != 0) {
        *t = Transition { dur: t.dur, align: t.align, off: t.off, ..Default::default() };
        hit = true
    }
    let mut free = |s: &mut ParamSet| {
        for id in s.links().map(|l| l.0.clone()).collect::<Vec<_>>() {
            hit |= s.unlink(&id);
        }
    };
    free(&mut c.video);
    free(&mut c.gen_params);
    c.fx.iter_mut().for_each(|e| free(&mut e.params));
    if let Some(g) = c.grade.as_mut().filter(|g| g.nodes.iter().any(|n| n.params.has_links())) {
        Arc::make_mut(g).nodes.iter_mut().for_each(|n| free(&mut n.params));
    }
    hit
}
