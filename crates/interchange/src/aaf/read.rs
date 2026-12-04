//! An AAF composition as a timeline: "AAF Object Specification v1.1" and "AAF Edit Protocol" (AMWA). Clips are followed through master packages to files and
//! tapes; what the timeline cannot hold is said.
use super::cfb::{Cfb, Guid};
use super::model::class_id;
use super::store::{Obj, Prop, auid, read as objects};
use super::write::{CLIP, FADE, HEAD, MARKER, MIX, PLACE, SOURCE, TRACK, TRANSITION};
use crate::build::{Cut, Draft, Import, TrackDraft};
use crate::exact::{bounded, rate_ratio, time_ratio};
use crate::media::{Source, Timing};
use crate::url;
use pn_base::*;
use pn_model::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

// Data definitions (AAF Object Specification, appendix of data definitions: those of SMPTE labels and those of before).
const PICTURE: [Guid; 3] = [auid("01030202-0100-0000-060e-2b3404010101"), auid("6f3c8ce1-6cef-11d2-807d-006008143e6f"), auid("05cba732-1daa-11d3-80ad-006008143e6f")];
const SOUND: [Guid; 2] = [auid("01030202-0200-0000-060e-2b3404010101"), auid("78e1ebe1-6cef-11d2-807d-006008143e6f")];
const TIMECODE: [Guid; 2] = [auid("01030201-0100-0000-060e-2b3404010101"), auid("7f275e81-77e5-11d2-807f-006008143e6f")];
// Operations and parameters (the same appendix).
const SPEED: Guid = auid("9d2ea890-0968-11d3-8a38-0050040ef7d2");
const REPEAT: Guid = auid("9d2ea891-0968-11d3-8a38-0050040ef7d2");
const GAIN: [Guid; 2] = [auid("9d2ea894-0968-11d3-8a38-0050040ef7d2"), auid("9d2ea895-0968-11d3-8a38-0050040ef7d2")];
const PAN: Guid = auid("9d2ea893-0968-11d3-8a38-0050040ef7d2");
const DISSOLVES: [Guid; 4] = [auid("0c3bea40-fc05-11d2-8a29-0050040ef7d2"), auid("0c3bea41-fc05-11d2-8a29-0050040ef7d2"), auid("0c3bea42-fc05-11d2-8a29-0050040ef7d2"), auid("2311bd90-b5da-4285-aa3a-8552848779b3")];
const WIPE: Guid = auid("0c3bea44-fc05-11d2-8a29-0050040ef7d2");
const DIP: Guid = auid("0c3bea43-fc05-11d2-8a29-0050040ef7d2");
pub(super) const RATIO: Guid = auid("72559a80-24d7-11d3-8a50-0050040ef7d2");
pub(super) const AMPLITUDE: Guid = auid("e4962321-2267-11d3-8a4c-0050040ef7d2");
pub(super) const PAN_VALUE: Guid = auid("e4962322-2267-11d3-8a4c-0050040ef7d2");
const TOP: Guid = auid("0d010102-0101-0700-060e-2b3404010101");
const LOG: Guid = auid("15829ec3-1f24-458a-960d-c65bb23c2aa1");
const CONSTANT: Guid = auid("5b6c85a5-0ede-11d3-80a9-006008143e6f");
/// What Avid calls a level along a clip, and the source that is shown at every frame of a change of speed (measured in files of Media Composer).
const CLIP_RATIO: Guid = auid("47c00f7d-fb55-11d3-9ff7-0004ac969f50");
pub(super) const OFFSETS: Guid = auid("8d56827d-847e-11d5-935a-50f857c10000");
/// Clips of a document, and how deep its segments lie in each other.
const CLIPS: usize = 200_000;
const DEEP: usize = 32;
/// Packages that a clip leads through.
const CHAIN: usize = 24;
const MARKERS: usize = 100_000;
/// Slots of sound that are one track.
const WIDE: u64 = 64;

#[derive(Copy, Clone, Debug, PartialEq)]
enum Kind {
    Picture,
    Sound,
    Timecode,
    Other,
}
fn kind(o: &Obj) -> Kind {
    match o.weak(0x0201) {
        Some(d) if PICTURE.contains(&d) => Kind::Picture,
        Some(d) if SOUND.contains(&d) => Kind::Sound,
        Some(d) if TIMECODE.contains(&d) => Kind::Timecode,
        _ => Kind::Other,
    }
}
fn rate_of(slot: &Obj) -> Option<(i64, i64)> {
    slot.ratio(0x4b01).filter(|(n, d)| *n > 0 && *d > 0 && *n as f64 / *d as f64 <= 1e6)
}
/// Edit units of a slot as time.
fn time(n: i64, (num, den): (i64, i64)) -> Time {
    bounded((n as i128 * den as i128 * FLICKS as i128).checked_div(num as i128).unwrap_or(0)).unwrap_or(Time::ZERO)
}
fn is(o: &Obj, class: &str) -> bool {
    o.class == class_id(class)
}
pub(super) struct File {
    pub root: Obj,
}
impl File {
    pub fn open(c: &Cfb) -> Result<File> {
        // (what describes the model is not looked at: the numbers of its properties are those of the specification)
        let root = objects(c, &[0x0001])?;
        ensure!(root.one(0x0002).is_some(), "it is a compound file, but no AAF");
        Ok(File { root })
    }
    pub fn content(&self) -> Option<&Obj> {
        self.root.one(0x0002)?.one(0x3b03)
    }
    /// What its operations are called.
    pub fn operations(&self) -> HashMap<Guid, String> {
        let d = self.root.one(0x0002).and_then(|h| h.one(0x3b04));
        d.map(|d| d.set(0x2603)).unwrap_or_default().iter().filter_map(|(k, o)| Some((k.as_slice().try_into().ok()?, o.text(0x1b02)?))).collect()
    }
    pub fn mobs(&self) -> Vec<(&[u8], &Obj)> {
        self.content().map(|c| c.set(0x1901)).unwrap_or_default().iter().map(|(k, o)| (k.as_slice(), o)).collect()
    }
    /// Essence that the file holds itself: the package it is of, and the stream.
    pub fn essence(&self) -> Vec<(&[u8], usize)> {
        let stream = |o: &Obj| match o.props.get(&0x2702) {
            Some(Prop::Stream(i)) => Some(*i),
            _ => None,
        };
        self.content().map(|c| c.set(0x1902)).unwrap_or_default().iter().filter_map(|(k, o)| Some((k.as_slice(), stream(o)?))).collect()
    }
}
/// The file that essence inside of an AAF is taken out into: beside it, in a folder of its own.
pub(super) fn out_of(folder: &Path, name: &str, mob: &[u8]) -> PathBuf {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).take(80).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    let clean = if clean.is_empty() { "Sound".into() } else { clean };
    // (packages may have one name)
    let tag: String = mob.iter().rev().take(4).map(|b| format!("{b:02x}")).collect();
    folder.join(format!("{clean} {tag}.wav"))
}
pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    let c = Cfb::open(bytes)?;
    let f = File::open(&c)?;
    let mobs: HashMap<&[u8], &Obj> = f.mobs().into_iter().collect();
    let comps: Vec<(&[u8], &Obj)> = f.mobs().into_iter().filter(|m| is(m.1, "CompositionMob")).collect();
    ensure!(!comps.is_empty(), "it holds no composition: {} packages of media alone", mobs.len());
    // those that are asked for: marked as such, else those that no other one shows
    let mut tops: Vec<&[u8]> = comps.iter().filter(|c| c.1.guid(0x4408) == Some(TOP)).map(|c| c.0).collect();
    if tops.is_empty() {
        let mut shown: HashSet<Vec<u8>> = HashSet::new();
        for (_, o) in &comps {
            o.list(0x4403).iter().for_each(|s| named(s, &mut shown, 0))
        }
        tops = comps.iter().map(|c| c.0).filter(|k| !shown.contains(*k)).collect();
        if tops.is_empty() {
            tops = vec![comps[0].0]
        }
    }
    let essence: HashSet<&[u8]> = f.essence().into_iter().map(|e| e.0).collect();
    let mut r = Reader { mobs, essence, imp, drafts: HashMap::new(), clips: 0, ops: f.operations(), names: HashMap::new() };
    let name = r.imp.opts.name.clone();
    for (i, k) in tops.iter().enumerate().filter(|_| !name.is_empty()) {
        r.names.insert(k.to_vec(), if i == 0 { name.clone() } else { format!("{name} {}", i + 1) });
    }
    for k in tops {
        let h = r.composition(k, 0)?;
        r.imp.mark_main(h)
    }
    Ok(())
}
/// Packages that a segment names, itself and inside.
fn named(o: &Obj, out: &mut HashSet<Vec<u8>>, deep: usize) {
    if deep > 64 {
        return;
    }
    if let Some(id) = o.data(0x1101) {
        out.insert(id.to_vec());
    }
    for p in o.props.values() {
        match p {
            Prop::One(x) => named(x, out, deep + 1),
            Prop::List(v) => v.iter().for_each(|x| named(x, out, deep + 1)),
            Prop::Set(v) => v.iter().for_each(|x| named(&x.1, out, deep + 1)),
            _ => {}
        }
    }
}
struct Reader<'r, 'o, 'i> {
    mobs: HashMap<&'o [u8], &'o Obj>,
    essence: HashSet<&'o [u8]>,
    imp: &'r mut Import<'i>,
    drafts: HashMap<Vec<u8>, Id>,
    clips: usize,
    ops: HashMap<Guid, String>,
    /// What compositions that were asked for are called here.
    names: HashMap<Vec<u8>, String>,
}
/// What is done to what lies inside of an operation.
#[derive(Clone, Default)]
struct Done {
    /// Source time per time of the timeline.
    speed: Option<f64>,
    /// Units of the result of that, all of it.
    whole: i64,
    freeze: bool,
    /// Units of the result, and of the source at it.
    map: Vec<(f64, f64)>,
    gain: Option<Gain>,
    pan: Option<f64>,
}
#[derive(Clone)]
enum Gain {
    Flat(f64),
    /// Share of the length, factor; how it goes between them; units that the length is (all of what it lies on, also under transitions).
    Keys(Vec<(f64, f64)>, Interp, i64),
}
/// Where a clip of a package leads.
#[derive(Debug, Default)]
struct Found {
    path: String,
    name: String,
    reel: String,
    /// Seconds of the file where the clip begins.
    at: Time,
    /// Timecode of the beginning of the file.
    tc: Option<(i64, FrameRate, bool)>,
    rate: Option<FrameRate>,
    size: Option<(u32, u32)>,
    length: Option<Time>,
    channels: u32,
    sample_rate: u32,
    /// From nought, where the clip is one channel of several.
    channel: Option<usize>,
    /// Which sound of its file it is, and the channels of all of them, where several packages are of one file.
    stream: usize,
    streams: Vec<u32>,
    still: bool,
}
impl<'o> Reader<'_, 'o, '_> {
    fn composition(&mut self, id: &[u8], deep: usize) -> Result<Id> {
        if let Some(h) = self.drafts.get(id) {
            return Ok(*h);
        }
        ensure!(deep <= 16, "compositions lie more than 16 deep in each other");
        let h = self.imp.reserve();
        self.drafts.insert(id.to_vec(), h);
        let mob = *self.mobs.get(id).context("a composition is missing")?;
        let slots: Vec<&Obj> = mob.list(0x4403).iter().collect();
        let seg = |s: &'o Obj| s.one(0x4803);
        let of = |s: &&'o Obj| seg(s).map_or(Kind::Other, kind);
        let mut d = Draft::default();
        d.seq.name = self.names.get(id).cloned().or_else(|| mob.text(0x4402)).unwrap_or_default();
        // the rate: that of the picture, else of the timecode, else a rate that frames can have
        let frames = |r: (i64, i64)| rate_ratio(r.0 as f64 / r.1 as f64).filter(|x| (1.0..=1000.0).contains(&(x.0 as f64 / x.1 as f64))).map(|x| FrameRate::new(x.0 as i32, x.1 as i32));
        let first = |k: Kind| slots.iter().filter(|s| of(s) == k).find_map(|s| rate_of(s)).and_then(frames);
        let tc = slots.iter().filter(|s| of(s) == Kind::Timecode).find_map(|s| timecode_in(seg(s)?).zip(rate_of(s)));
        let rate = first(Kind::Picture).or_else(|| tc.as_ref().and_then(|t| frames(t.1))).or_else(|| first(Kind::Sound).filter(|r| r.fps() <= 240.0));
        d.seq.rate = match rate {
            Some(r) => r,
            None => {
                self.imp.notes.assumed("the document does not say its frame rate", &d.seq.name);
                self.imp.rate
            }
        };
        if let Some(((start, fps, drop), _)) = tc {
            let r = FrameRate::new(fps.clamp(1, 1000) as i32, 1);
            let base = if d.seq.rate.nominal() == r.nominal() { d.seq.rate } else { r };
            d.seq.start_tc = base.from_frame(start.clamp(0, base.nominal() * 86_400));
            d.seq.drop_frame = drop
        }
        (d.seq.width, d.seq.height) = self.imp.size;
        let mut size = None;
        let (mut video, mut audio): (Vec<(i64, TrackDraft)>, Vec<(i64, Line)>) = (vec![], vec![]);
        for (i, s) in slots.iter().enumerate() {
            let Some(segment) = seg(s) else { continue };
            let k = kind(segment);
            if is(s, "EventMobSlot") {
                self.markers(s, segment, &mut d.seq);
                continue;
            }
            let Some(rate) = rate_of(s) else {
                if matches!(k, Kind::Picture | Kind::Sound) {
                    self.imp.notes.dropped("tracks without a rate", s.text(0x4802).unwrap_or_default())
                }
                continue;
            };
            if !matches!(k, Kind::Picture | Kind::Sound) {
                if k == Kind::Other {
                    self.imp.notes.dropped("tracks that are neither picture nor sound", s.text(0x4802).unwrap_or_default())
                }
                continue;
            }
            let name = s.text(0x4802).unwrap_or_default();
            let mark = segment.tagged(TRACK).filter(|_| k == Kind::Sound).and_then(|x| Mark::of(&x));
            let mut t = Line { out: TrackDraft::new(if k == Kind::Sound { TrackKind::Audio } else { TrackKind::Video }, &name), heard: vec![], of: vec![], mark, rate, at: Time::ZERO, sound: k == Kind::Sound, size: None, skipped: 0 };
            let len = segment.int(0x0202).unwrap_or(0);
            self.segment(&mut t, segment, len, &Done::default(), deep, 0)?;
            size = size.or(t.size);
            let order = s.int(0x4804).filter(|n| *n > 0).unwrap_or(i as i64 + 1);
            // edits that are finer than frames are kept
            if k == Kind::Sound && rate.1 == 1 && (8000..=768_000).contains(&rate.0) {
                t.out.samples = rate.0 as u32
            }
            if k == Kind::Sound { audio.push((order, t)) } else { video.push((order, t.out)) }
        }
        if let Some(s) = size {
            (d.seq.width, d.seq.height) = s
        }
        video.sort_by_key(|x| x.0);
        audio.sort_by_key(|x| x.0);
        d.video = video.into_iter().map(|x| x.1).collect();
        d.audio = joined(audio.into_iter().map(|x| x.1).collect(), self.imp);
        self.imp.set(h, d);
        Ok(h)
    }
    /// Comments along a composition are markers.
    fn markers(&mut self, slot: &Obj, segment: &Obj, seq: &mut Sequence) {
        let rate = slot.ratio(0x4901).filter(|(n, d)| *n > 0 && *d > 0 && *n as f64 / *d as f64 <= 1e6);
        let one = [segment.clone()];
        let list = if is(segment, "Sequence") { segment.list(0x1001) } else { &one };
        let is_marker = |o: &&Obj| is(o, "CommentMarker") || is(o, "DescriptiveMarker");
        let Some(rate) = rate else {
            if list.iter().any(|o| is_marker(&o)) {
                self.imp.notes.dropped("markers without a rate", &seq.name)
            }
            return;
        };
        let origin = slot.int(0x4902).unwrap_or(0);
        for o in list.iter().filter(is_marker) {
            if seq.markers.len() >= MARKERS {
                self.imp.notes.dropped("markers beyond the first 100,000", &seq.name);
                return;
            }
            let text = o.text(0x0602).unwrap_or_default();
            // (one unit is how long a moment is)
            let len = o.int(0x0202).filter(|n| *n > 1).map_or(Time::ZERO, |n| time(n, rate));
            let mut m = Marker { name: text.clone(), dur: len, ..Default::default() };
            // what we said ourselves, while it says what is read by others
            if let Some(x) = o.tagged(MARKER).and_then(|x| serde_json::from_str::<Marker>(&x).ok()).filter(|x| marker_text(x) == text) {
                let dur = if x.dur.0 > 0 && len.0 == 0 || (x.dur - len).abs() <= time(1, rate) { x.dur } else { len };
                m = Marker { dur, others: None, ..x }
            }
            m.id = 0;
            m.t = time(o.int(0x0601).unwrap_or(0).saturating_sub(origin), rate);
            seq.markers.push(m)
        }
    }
    /// A segment of so many units from where the line is; the line goes on behind it.
    fn segment(&mut self, t: &mut Line, o: &'o Obj, len: i64, done: &Done, deep: usize, inside: usize) -> Result<()> {
        ensure!(inside <= DEEP, "its segments lie more than {DEEP} deep in each other");
        let n = len.max(0);
        let from = t.at;
        let dur = time(n, t.rate);
        let end = bounded(from.0 as i128 + dur.0 as i128).unwrap_or(from);
        match o {
            o if is(o, "Sequence") => {
                self.sequence(t, o, (inside > 0).then_some(n), done, deep, inside)?;
                t.at = end.max(t.at);
                return Ok(());
            }
            o if is(o, "SourceClip") => self.clip(t, o, from, end, done, deep)?,
            o if is(o, "Filler") => {}
            o if is(o, "OperationGroup") => {
                let mut x = done.clone();
                let op = o.weak(0x0b01).unwrap_or([0; 16]);
                let inputs = o.list(0x0b02);
                let first = inputs.first();
                let place = t.out.track.name.clone();
                if op == SPEED || op == REPEAT {
                    let m = first.and_then(|f| f.int(0x0202)).unwrap_or(n);
                    let ratio = param(o, RATIO).and_then(constant).filter(|r| r.is_finite() && r.abs() > 1e-6);
                    // both lengths say how fast it is; the ratio, of the result to the source, where they are the same, and whether it runs back
                    let whole = o.int(0x0202).filter(|n| *n > 0).unwrap_or(n).max(1);
                    // (of both the ratio is finer, where it is that of these lengths)
                    let same = ratio.filter(|r| m > 0 && (whole as f64 / r.abs() - m as f64).abs() <= 1.0);
                    let k = if m != whole && m > 0 && same.is_none() { m as f64 / whole as f64 } else { ratio.map_or(1.0, |r| 1.0 / r.abs()) };
                    let k = if ratio.is_some_and(|r| r < 0.0) { -k } else { k };
                    match param(o, OFFSETS).and_then(points) {
                        Some(v) if v.len() > 1 => x.map = v,
                        _ if param(o, RATIO).is_some_and(|p| is(p, "VaryingValue")) => self.imp.notes.approximated("speeds that change: their mean", &place),
                        _ => {}
                    }
                    x.freeze |= op == REPEAT || m <= 1 && n > 1 && ratio.is_none();
                    x.speed = Some(x.speed.unwrap_or(1.0) * k);
                    x.whole = whole
                } else if GAIN.contains(&op) {
                    match param(o, AMPLITUDE).or_else(|| param(o, CLIP_RATIO)) {
                        Some(p) if is(p, "VaryingValue") => x.gain = keys(p).map(|(k, i)| Gain::Keys(k, i, o.int(0x0202).filter(|w| *w > 0).unwrap_or(n + t.skipped))),
                        Some(p) => x.gain = constant(p).map(Gain::Flat),
                        None => {}
                    }
                } else if op == PAN {
                    x.pan = param(o, PAN_VALUE).and_then(constant)
                } else if inputs.len() > 1 && t.sound {
                    // sounds side by side in one clip: each is a channel of what they are of
                    if self.combined(t, o, inputs, n, &x, deep, inside)? {
                        t.at = end;
                        return Ok(());
                    }
                    self.imp.notes.approximated("sounds that are combined into one clip: the first of them", &place)
                } else {
                    let name = self.ops.get(&op).cloned().unwrap_or_else(|| hex(&op));
                    self.imp.notes.dropped("effects", format!("{place} {name}"))
                }
                if let Some(f) = first {
                    // inside of a change of speed the length is that of the result; a sequence of one clip there (Media Composer writes its source so) is
                    // that clip, as long as the result, not as its source
                    let f = match f.list(0x1001) {
                        [one] if (op == SPEED || op == REPEAT) && is(f, "Sequence") => one,
                        _ => f,
                    };
                    self.segment(t, f, n, &x, deep, inside + 1)?
                }
            }
            o if is(o, "Selector") => {
                if !o.list(0x0f02).is_empty() {
                    self.imp.notes.dropped("alternatives that are not chosen", &t.out.track.name)
                }
                if let Some(s) = o.one(0x0f01) {
                    self.segment(t, s, n, done, deep, inside + 1)?
                }
            }
            o if is(o, "EssenceGroup") => {
                if let Some(s) = o.list(0x0501).first() {
                    self.segment(t, s, n, done, deep, inside + 1)?
                }
            }
            o if is(o, "NestedScope") => {
                // the last slot is what is seen
                let v = o.list(0x0c01);
                if v.len() > 1 {
                    self.imp.notes.approximated("layers inside of one track: the uppermost", &t.out.track.name)
                }
                if let Some(s) = v.last() {
                    self.segment(t, s, n, done, deep, inside + 1)?
                }
            }
            o if is(o, "Pulldown") => {
                if let Some(s) = o.one(0x0d01) {
                    self.segment(t, s, n, done, deep, inside + 1)?
                }
            }
            o if is(o, "ScopeReference") => {}
            _ => self.imp.notes.dropped("segments of other kinds", &t.out.track.name),
        }
        t.at = end;
        Ok(())
    }
    /// Sounds that are put side by side into one clip, where they are channels of one recording at one place: a clip that plays those. (What adds them up is
    /// no such thing.)
    #[allow(clippy::too_many_arguments)]
    fn combined(&mut self, t: &mut Line, o: &'o Obj, inputs: &'o [Obj], n: i64, done: &Done, deep: usize, inside: usize) -> Result<bool> {
        let name = o.weak(0x0b01).and_then(|op| self.ops.get(&op)).map(|n| n.to_lowercase()).unwrap_or_default();
        if inputs.len() > WIDE as usize || name.contains("mix") {
            return Ok(false);
        }
        let mut parts: Vec<(Clip, In, u32)> = vec![];
        for i in inputs {
            let mut l = Line { out: TrackDraft::new(TrackKind::Audio, &t.out.track.name), heard: vec![], of: vec![], mark: None, rate: t.rate, at: t.at, sound: true, size: None, skipped: t.skipped };
            self.segment(&mut l, i, n, done, deep, inside + 1)?;
            match (l.out.clips.pop(), l.heard.pop(), l.of.pop()) {
                (Some(c), Some(h), Some(of)) if l.out.clips.is_empty() && l.out.cuts.is_empty() => parts.push((c, h, of)),
                _ => return Ok(false),
            }
        }
        let (first, _, of) = parts[0].clone();
        let mut order = vec![];
        for (c, h, _) in &parts {
            match h {
                In::One(s, k) if *s == first.stream && place_of(c) == place_of(&first) && c.audio == first.audio && !order.contains(&(*k + 1)) && *k < 255 => order.push(*k + 1),
                _ => return Ok(false),
            }
        }
        // (the channels of its recording that it leaves out are silent)
        order.resize(order.len().max(of as usize), 0);
        let mut c = first;
        (c.channel_mode, c.channel_order) = (0, order_of(order));
        t.push(c, In::Whole, 0);
        Ok(true)
    }
    /// `most`: what lies behind it is not shown.
    fn sequence(&mut self, t: &mut Line, o: &'o Obj, most: Option<i64>, done: &Done, deep: usize, inside: usize) -> Result<()> {
        // where each part begins and ends, transitions taken out of both sides
        enum P<'o> {
            Part(&'o Obj, i64, i64),
            Trans(&'o Obj, i64, i64, i64),
        }
        let mut parts: Vec<P> = vec![];
        let mut at = 0i64;
        for c in o.list(0x1001) {
            let n = c.int(0x0202).unwrap_or(0).clamp(0, 1 << 48);
            if is(c, "Transition") {
                at -= n;
                let cut = c.int(0x1802).unwrap_or(n / 2).clamp(0, n);
                parts.push(P::Trans(c, at, n, cut));
            } else {
                ensure!(at.abs() < 1 << 52, "a track is too long");
                parts.push(P::Part(c, at, at + n));
                at += n
            }
        }
        let base = t.at;
        let lead = std::mem::take(&mut t.skipped);
        let empty = |p: &P| matches!(p, P::Part(o, ..) if is(o, "Filler"));
        for i in 0..parts.len() {
            match &parts[i] {
                P::Trans(c, from, n, cut) => {
                    let (before, after) = (i.checked_sub(1).and_then(|k| parts.get(k)), parts.get(i + 1));
                    // over nothing it is a fade: all of it belongs to the side that is there
                    let cut = match (before.is_some_and(|p| !empty(p)), after.is_some_and(|p| !empty(p))) {
                        (false, true) => 0,
                        (true, false) => *n,
                        _ => *cut,
                    };
                    let (tr, told, sure) = self.transition(c, t, *n, cut);
                    let u = |k: i64| time(k, t.rate);
                    let abs = bounded(base.0 as i128 + u(from + cut).0 as i128).unwrap_or(base);
                    // (what Pounce said of its exact length and place, where it is what the units say to one of them)
                    let one = u(1);
                    let told = told.filter(|(d, a)| {
                        let b = Time((d.0 as f64 * a.clamp(0.0, 1.0) as f64).round() as i64);
                        d.0 > 0 && (sure || (b - u(cut)).abs() <= one && (*d - b - u(n - cut)).abs() <= one)
                    });
                    match told {
                        Some((dur, align)) => t.out.cuts.push(Cut { at: abs, before: u(cut), after: u(n - cut), tr: Transition { dur, align, ..tr }, told: true }),
                        None => t.out.cuts.push(Cut { at: abs, before: u(cut), after: u(n - cut), tr: Transition { dur: u(*n), ..tr }, told: false }),
                    }
                }
                P::Part(c, from, to) => {
                    let (mut a, mut b) = (*from, *to);
                    if let Some(P::Trans(_, f, n, cut)) = i.checked_sub(1).and_then(|k| parts.get(k)) {
                        let fade = i < 2 || parts.get(i - 2).is_none_or(empty);
                        a = f + if fade { 0 } else if empty(&parts[i]) { *n } else { *cut }
                    }
                    if let Some(P::Trans(_, f, n, cut)) = parts.get(i + 1) {
                        let fade = parts.get(i + 2).is_none_or(empty);
                        b = f + if fade { *n } else if empty(&parts[i]) { 0 } else { *cut }
                    }
                    let (a, b, from) = ((a - lead).max(0), most.map_or(b - lead, |m| (b - lead).min(m)), from - lead);
                    if b <= a || empty(&parts[i]) {
                        continue;
                    }
                    t.at = bounded(base.0 as i128 + time(a, t.rate).0 as i128).unwrap_or(base);
                    t.skip(a - from);
                    self.segment(t, c, b - a, done, deep, inside + 1)?;
                    t.skip(0)
                }
            }
        }
        t.at = bounded(base.0 as i128 + time(at.max(0), t.rate).0 as i128).unwrap_or(base);
        Ok(())
    }
    /// The transition, and its exact length and place where Pounce said them.
    /// `n`, `cut`: its length and where its cut lies, in units; the third: what Pounce said of it is sure (it wrote it so in this place).
    fn transition(&mut self, c: &Obj, t: &Line, n: i64, cut: i64) -> (Transition, Option<(Time, f32)>, bool) {
        let op = c.one(0x1801).and_then(|o| o.weak(0x0b01)).unwrap_or([0; 16]);
        let own = c.tagged(TRANSITION);
        let said = own.as_deref().and_then(|x| serde_json::from_str::<serde_json::Value>(x).ok());
        if let Some(v) = said.as_ref().filter(|v| t.sound && (*v == FADE || v["type"] == FADE)) {
            // (a fade of a clip; its curve and its parts over cuts where Pounce said them)
            let (tr, _) = crate::transitions::from_name("Cross Dissolve", true);
            return (Transition { kind: FADE.into(), others: v.is_object().then(|| std::sync::Arc::new(v.clone())), ..tr }, None, false);
        }
        let sure = said.as_ref().and_then(|v| v.get("as")).is_some_and(|x| *x == serde_json::json!([n, cut]));
        let told = said.as_ref().and_then(|v| Some((Time(v.get("dur")?.as_i64()?), v.get("align")?.as_f64()? as f32)));
        let own = own.and_then(|x| serde_json::from_str::<Transition>(&x).ok()).filter(|x| crate::transitions::exists(&x.kind));
        let (mut tr, _) = crate::transitions::from_name("Cross Dissolve", t.sound);
        let kind = match op {
            o if DISSOLVES.contains(&o) => crate::transitions::DISSOLVE,
            WIPE => "wipe",
            DIP => "dip_to_color",
            // (other programmes have their own, which say it in their names)
            o if self.ops.get(&o).is_some_and(|n| n.to_lowercase().contains("dissolve")) => crate::transitions::DISSOLVE,
            _ => {
                self.imp.notes.approximated("transitions of other kinds: a dissolve", &t.out.track.name);
                crate::transitions::DISSOLVE
            }
        };
        if !t.sound {
            tr.kind = kind.into()
        }
        // what we said ourselves, while the operation is the one that we wrote for it
        if let Some(x) = own.filter(|x| if t.sound { x.kind == tr.kind } else { x.kind != crate::transitions::AUDIO_FADE && super::write::operation(&x.kind) == op }) {
            (tr.kind, tr.params) = (x.kind, x.params)
        }
        (tr, told, sure)
    }
    fn clip(&mut self, t: &mut Line, o: &'o Obj, from: Time, end: Time, done: &Done, deep: usize) -> Result<()> {
        let Some(id) = o.data(0x1101).filter(|d| d.iter().any(|b| *b != 0)) else { return Ok(()) };
        let slot = o.int(0x1102).unwrap_or(0);
        self.clips += 1;
        ensure!(self.clips <= CLIPS, "it holds more than {CLIPS} clips");
        let Some(mob) = self.mobs.get(id).copied() else {
            self.imp.notes.dropped("clips of packages that are not there", &t.out.track.name);
            return Ok(());
        };
        let skip = time(t.skipped, t.rate);
        let speed = done.speed.filter(|_| !done.freeze).unwrap_or(1.0);
        let dur = end - from;
        // (what goes back begins at its end: what is not seen of it at the end lies before)
        let unseen = if speed < 0.0 && done.whole > 0 { (time(done.whole, t.rate) - skip - dur).max(Time::ZERO) } else { skip };
        // where its source begins: to the tick where Pounce said it and the units say the same to one of them
        let written = time(o.int(0x1201).unwrap_or(0), t.rate);
        let told = o.tagged(SOURCE).and_then(|x| x.trim().parse::<i64>().ok()).map(Time).filter(|x| (*x - written).abs() <= time(1, t.rate));
        let base = told.unwrap_or(written);
        // (what stands still holds its frame, also under a transition)
        let start = base + if done.freeze { Time::ZERO } else { unseen.mul_f64(speed.abs()) };
        let mut c = Clip { start: from, dur, name: o.tagged(CLIP).and_then(|x| serde_json::from_str(&x).ok()).or_else(|| mob.text(0x4402)).unwrap_or_default(), speed: speed.abs(), reverse: speed < 0.0, freeze: done.freeze, ..Default::default() };
        if done.map.len() > 1 && !done.freeze {
            let v = remap_of(&done.map, t.rate, time(t.skipped, t.rate), base, dur);
            if v.len() > 1 {
                c.remap = v;
                (c.speed, c.reverse) = (1.0, false)
            }
        }
        let ramp = c.remap.len() > 1;
        if let Some(g) = &done.gain {
            let s = schemas::clip_audio();
            match g {
                Gain::Flat(k) => c.audio.set_f(s, "volume", db(*k)).unwrap_or(()),
                Gain::Keys(v, how, whole) => {
                    // (the curve lies over all that is played of it, from what lies under the transition before it on)
                    let all = time(*whole, t.rate);
                    let keys: Vec<Keyframe> = v.iter().map(|(p, k)| Keyframe { interp: *how, ..Keyframe::new(all.mul_f64(p.clamp(0.0, 1.0)) - skip, db(*k)) }).collect();
                    c.audio.set_keys(s, "volume", keys).unwrap_or(())
                }
            }
        }
        if let Some(p) = done.pan {
            // 0 is left, 1 is right
            c.audio.set_f(schemas::clip_audio(), "pan", ((p - 0.5) * 200.0).clamp(-100.0, 100.0) as f32).unwrap_or(())
        }
        // (of a speed map the lowest source, as the clip has it)
        let lowest = |c: &mut Clip| c.src_in = c.source_range().0.max(Time::ZERO);
        if is(mob, "CompositionMob") {
            c.kind = ClipKind::Compound;
            c.sequence = self.composition(&id.to_vec(), deep + 1)?;
            c.src_in = start;
            if ramp {
                c.remap.iter_mut().for_each(|r| r.src = r.src.max(Time::ZERO));
                lowest(&mut c)
            }
            t.push(c, In::Whole, 0);
            return Ok(());
        }
        let f = self.follow(id, slot, start, t);
        c.src_in = f.at.max(Time::ZERO);
        let mut used = dur.mul_f64(if done.freeze { 0.0 } else { speed.abs() });
        if ramp {
            // the map is of the package that the clip plays; its file may begin elsewhere
            let by = f.at - start;
            c.remap.iter_mut().for_each(|r| r.src = (r.src + by).max(Time::ZERO));
            lowest(&mut c);
            used = c.source_span()
        }
        let mut s = Source {
            path: f.path.clone(),
            name: f.name.clone(),
            reel: f.reel.clone(),
            timing: Timing::Start,
            duration: f.length,
            rate: f.rate,
            size: f.size,
            still: f.still,
            video_streams: !t.sound as u32,
            audio_streams: t.sound as u32,
            sample_rate: f.sample_rate,
            ..Default::default()
        };
        if let Some((n, r, drop)) = f.tc {
            (s.start_tc, s.tc_rate, s.drop) = (Some(n), Some(r), drop)
        }
        if t.sound {
            s.channels = if f.streams.len() > 1 { f.streams.clone() } else { vec![f.channels.max(1)] };
            s.audio_streams = s.channels.len() as u32;
            c.stream = f.stream as u32
        }
        s.uses(c.src_in, c.src_in + used);
        t.size = t.size.or(f.size.filter(|_| !t.sound));
        let many = f.channels > 1;
        c.media = self.imp.source(s);
        // one channel of several says which
        let heard = match f.channel.filter(|_| many) {
            Some(_) if o.tagged(MIX).is_some() => In::Mix,
            Some(k) => In::One(f.stream as u32, k),
            None => In::Whole,
        };
        c.channel_mode = heard.mode();
        // (where Pounce said its place to the tick: taken where the clip is made, `build::exactly`)
        let said = |k: &str| o.tagged(k).and_then(|x| serde_json::from_str::<serde_json::Value>(&x).ok()).filter(|_| t.sound);
        let mut own = serde_json::Map::new();
        if let Some(v) = said(PLACE) {
            own.insert(crate::build::PLACED.into(), v);
        }
        // (a transition that had no room left in the document: given back where it is still not there)
        if let Some(v) = said(HEAD) {
            own.insert(crate::build::HEADED.into(), v);
        }
        if !own.is_empty() {
            c.others = Some(std::sync::Arc::new(serde_json::Value::Object(own)))
        }
        t.push(c, heard, f.channels);
        Ok(())
    }
    /// From a package to the file it comes from, and to the tape.
    fn follow(&mut self, id: &[u8], slot: i64, start: Time, t: &Line) -> Found {
        let mut f = Found { at: start, ..Default::default() };
        let (mut id, mut slot) = (id.to_vec(), slot);
        let mut seen: HashSet<Vec<u8>> = HashSet::new();
        // (of a file: where in it; of a tape: which timecode)
        let mut in_file: Option<Time> = None;
        let mut at = start;
        for _ in 0..CHAIN {
            if !seen.insert(id.clone()) {
                self.imp.notes.repaired("packages that lead back to themselves", &f.name);
                break;
            }
            let Some(mob) = self.mobs.get(id.as_slice()).copied() else { break };
            let name = mob.text(0x4402).unwrap_or_default();
            if f.name.is_empty() {
                f.name = name.clone()
            }
            let slots = mob.list(0x4403);
            let desc = mob.one(0x4701).filter(|_| is(mob, "SourceMob"));
            if let Some(d) = desc {
                if is(d, "TapeDescriptor") || is(d, "FilmDescriptor") || is(d, "RecordingDescriptor") || is(d, "ImportDescriptor") {
                    if f.reel.is_empty() && !is(d, "ImportDescriptor") {
                        f.reel = name
                    }
                    // the timecode beside the slot that is played
                    if let Some(x) = slots.iter().filter(|s| s.one(0x4803).is_some_and(|x| kind(x) == Kind::Timecode)).find_map(|s| timecode_in(s.one(0x4803)?)) {
                        let r = FrameRate::new(x.1.clamp(1, 1000) as i32, 1);
                        let r = f.rate.filter(|v| v.nominal() == r.nominal()).unwrap_or(r);
                        let begin = at - in_file.unwrap_or(Time::ZERO);
                        f.tc = Some((x.0 + r.to_frame_round(begin), r, x.2))
                    }
                } else if in_file.is_none() {
                    in_file = Some(at);
                    self.described(d, &id, &name, &mut f)
                }
            }
            let Some(s) = slots.iter().find(|s| s.int(0x4801) == Some(slot)).or_else(|| if slots.len() == 1 { slots.first() } else { None }) else { break };
            if is(mob, "MasterMob") && t.sound {
                // which of its sounds: the place among those that come from the same file
                let source = |s: &Obj| leaf(s.one(0x4803)?, 0).and_then(|c| c.data(0x1101).map(<[u8]>::to_vec));
                let mine = source(s);
                let same: Vec<&Obj> = slots.iter().filter(|x| x.one(0x4803).is_some_and(|y| kind(y) == Kind::Sound) && source(x) == mine).collect();
                if same.len() > 1 {
                    f.channel = same.iter().position(|x| std::ptr::eq(*x, s))
                }
                // several packages of one file are its streams
                let mut files: Vec<Vec<u8>> = vec![];
                for x in slots.iter().filter(|x| x.one(0x4803).is_some_and(|y| kind(y) == Kind::Sound)) {
                    if let Some(i) = source(x).filter(|i| !files.contains(i)) {
                        files.push(i)
                    }
                }
                let place = |i: &[u8]| self.mobs.get(i)?.one(0x4701)?.list(0x2f01).iter().find_map(|l| l.text(0x4001)).filter(|_| !self.essence.contains(i));
                if let Some(u) = mine.as_deref().and_then(place) {
                    files.retain(|i| place(i).as_ref() == Some(&u));
                    let wide = |i: &Vec<u8>| self.mobs.get(i.as_slice()).and_then(|m| m.one(0x4701)).and_then(|d| d.int(0x3d07)).filter(|n| (1..=512).contains(n)).map_or(1, |n| n as u32);
                    if files.len() > 1 {
                        (f.stream, f.streams) = (files.iter().position(|i| Some(i) == mine.as_ref()).unwrap_or(0), files.iter().take(64).map(wide).collect())
                    }
                }
            }
            let rate = rate_of(s).unwrap_or(t.rate);
            at += time(s.int(0x4b02).unwrap_or(0), rate);
            let Some((c, off)) = s.one(0x4803).and_then(|x| at_time(x, at, rate, 0)) else { break };
            if let Some(d) = c.data(0x1103).filter(|d| d.len() >= 4) {
                f.channel = (u32::from_le_bytes([d[0], d[1], d[2], d[3]]) as usize).checked_sub(1).or(f.channel)
            }
            at = off + time(c.int(0x1201).unwrap_or(0), rate);
            match c.data(0x1101).filter(|d| d.iter().any(|b| *b != 0)) {
                Some(next) => (id, slot) = (next.to_vec(), c.int(0x1102).unwrap_or(0)),
                None => break,
            }
        }
        f.at = in_file.unwrap_or(start);
        f
    }
    /// What a file package says of its file.
    fn described(&mut self, d: &Obj, id: &[u8], name: &str, f: &mut Found) {
        let base = self.imp.opts.base_dir.clone();
        for l in d.list(0x2f01) {
            if let Some(u) = l.text(0x4001).filter(|_| f.path.is_empty()) {
                f.path = url::to_path(&u, base.as_deref()).unwrap_or_default()
            }
        }
        // what lies in the document itself was taken out of it
        if self.essence.contains(id)
            && let Some(b) = &self.imp.opts.taken_out
        {
            f.path = out_of(b, name, id).to_string_lossy().into_owned()
        }
        if !name.is_empty() && f.name.is_empty() {
            f.name = name.into()
        }
        let mut each = |d: &Obj, f: &mut Found| {
            let r = d.ratio(0x3001).filter(|(n, m)| *n > 0 && *m > 0);
            if let Some((n, m)) = r {
                f.length = d.int(0x3002).filter(|l| *l > 0).map(|l| time(l, (n, m))).or(f.length);
                let fps = n as f64 / m as f64;
                if fps <= 1000.0 && d.int(0x3203).is_some() {
                    f.rate = rate_ratio(fps).map(|x| FrameRate::new(x.0 as i32, x.1 as i32))
                }
            }
            if let (Some(w), Some(h)) = (d.int(0x3203), d.int(0x3202)) {
                if (1..=65_536).contains(&w) && (1..=65_536).contains(&h) {
                    f.size = Some((w as u32, h as u32))
                }
            }
            if let Some(n) = d.int(0x3d07).filter(|n| (1..=512).contains(n)) {
                f.channels = f.channels.max(n as u32)
            }
            if let Some((n, m)) = d.ratio(0x3d03).filter(|x| x.0 > 0 && x.1 > 0) {
                f.sample_rate = (n / m) as u32
            }
            // the header of a WAVE file
            if let Some(b) = d.data(0x3801) {
                if let Some(p) = b.windows(4).position(|w| w == b"fmt ").filter(|p| b.len() >= p + 16) {
                    f.channels = f.channels.max(u16::from_le_bytes([b[p + 10], b[p + 11]]) as u32);
                    f.sample_rate = u32::from_le_bytes([b[p + 12], b[p + 13], b[p + 14], b[p + 15]])
                }
            }
        };
        each(d, f);
        // (descriptors of several kinds of essence in one file)
        d.all(0x3f01).into_iter().for_each(|x| each(x, f));
    }
}
/// A track that is being filled.
struct Line {
    out: TrackDraft,
    /// Of each clip: what of its recording it plays, and how many channels that has.
    heard: Vec<In>,
    of: Vec<u32>,
    mark: Option<Mark>,
    rate: (i64, i64),
    at: Time,
    sound: bool,
    size: Option<(u32, u32)>,
    /// Units that are cut off at the front of what comes next.
    skipped: i64,
}
impl Line {
    fn skip(&mut self, units: i64) {
        self.skipped = units
    }
    fn push(&mut self, c: Clip, heard: In, of: u32) {
        if c.dur.0 > 0 {
            self.out.clips.push(c);
            self.heard.push(heard);
            self.of.push(of)
        }
    }
}
/// What a slot plays of a recording.
#[derive(Copy, Clone, Debug, PartialEq)]
enum In {
    Whole,
    /// Which sound of the file, and which channel of that.
    One(u32, usize),
    /// A channel of what is heard as one.
    Mix,
}
impl In {
    /// As `Clip::channel_mode`, of a clip by itself.
    fn mode(self) -> u8 {
        match self {
            In::Whole => 0,
            In::One(_, 0) => 1,
            In::One(_, 1) => 2,
            In::One(_, k) => (4 + k).min(255) as u8,
            In::Mix => 3,
        }
    }
}
/// Which track of the timeline a slot is of, and which of its channels: what Pounce says of its own documents.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Mark {
    track: u64,
    channel: u64,
    of: u64,
}
impl Mark {
    fn of(text: &str) -> Option<Mark> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let n = |k: &str| v.get(k).and_then(|x| x.as_u64());
        Some(Mark { track: n("track")?, channel: n("channel")?, of: n("of")? }).filter(|m| (1..=WIDE).contains(&m.of) && (1..=m.of).contains(&m.channel))
    }
}
/// What a marker says where there is one text for it.
fn marker_text(m: &Marker) -> String {
    super::write::marker_text(m)
}
/// Where a clip is and what it plays there, whichever channel that is.
fn place_of(c: &Clip) -> impl PartialEq + use<> {
    (c.start, c.dur, c.media, c.sequence, c.src_in, c.reverse, c.freeze, c.speed.to_bits(), c.remap.clone())
}
/// An order of channels that says no more than it has to.
fn order_of(v: Vec<usize>) -> Vec<u8> {
    if v.iter().enumerate().all(|(i, n)| *n == i + 1) { vec![] } else { v.into_iter().map(|n| n.min(255) as u8).collect() }
}
fn db(k: f64) -> f32 {
    if k <= 1e-5 { -100.0 } else { (20.0 * k.log10()).clamp(-100.0, 30.0) as f32 }
}
fn hex(g: &Guid) -> String {
    g.iter().map(|b| format!("{b:02x}")).collect()
}
/// Start, frames a second and drop of a timecode, itself or inside.
fn timecode_in(o: &Obj) -> Option<(i64, i64, bool)> {
    if is(o, "Timecode") {
        return Some((o.int(0x1501)?, o.int(0x1502)?, o.data(0x1503).is_some_and(|d| d.first() == Some(&1))));
    }
    o.list(0x1001).iter().find_map(|x| if is(x, "Timecode") { timecode_in(x) } else { None })
}
fn param(o: &Obj, id: Guid) -> Option<&Obj> {
    o.all(0x0b03).into_iter().find(|p| p.guid(0x4c01) == Some(id))
}
fn number(d: &[u8]) -> Option<f64> {
    let i = |b: &[u8]| i32::from_le_bytes(b.try_into().expect("four")) as f64;
    match d.len() {
        8 => Some(i(&d[..4]) / i(&d[4..])).filter(|x| x.is_finite()),
        4 => Some(i(d)),
        _ => None,
    }
}
/// A speed map of an operation (`PARAM_SPEED_OFFSET_MAP_U`: units from its front, and where the source is, in units from `base`; straight from point to
/// point) as one of the clip that begins `skipped` into it and is `dur` long: its points from the front of the clip, those under its transitions too. A
/// point between two whole units that are one apart is on the way (Media Composer writes one at every half). Where the map does not reach an end of the
/// clip it goes on there as at its own end.
fn remap_of(map: &[(f64, f64)], rate: (i64, i64), skipped: Time, base: Time, dur: Time) -> Vec<RemapPoint> {
    let u = |k: f64| Time((k * rate.1 as f64 * FLICKS as f64 / rate.0 as f64).round() as i64);
    let whole = |x: f64| x.fract() == 0.0;
    let mut v: Vec<RemapPoint> = vec![];
    for (k, (at, src)) in map.iter().enumerate() {
        if at.abs() > 1e7 || src.abs() > 1e9 {
            continue;
        }
        let between = k > 0 && k + 1 < map.len() && !whole(*at) && whole(map[k - 1].0) && whole(map[k + 1].0) && map[k + 1].0 - map[k - 1].0 == 1.0;
        let p = u(*at) - skipped;
        if !between && v.last().is_none_or(|l| l.t < p) {
            v.push(RemapPoint::new(p, base + u(*src)))
        }
    }
    if v.len() < 2 {
        return vec![];
    }
    // (beyond its ends as it goes there)
    let on = |a: &RemapPoint, b: &RemapPoint, t: Time| RemapPoint::new(t, a.src + Time(((b.src - a.src).0 as f64 * time_ratio(t - a.t, b.t - a.t)).round() as i64));
    if v[0].t > Time::ZERO {
        let p = on(&v[0], &v[1], Time::ZERO);
        v.insert(0, p)
    }
    let n = v.len();
    if v[n - 1].t < dur {
        let p = on(&v[n - 2], &v[n - 1], dur);
        v.push(p)
    }
    v
}
/// Points of a value that changes, as they are written.
fn points(p: &Obj) -> Option<Vec<(f64, f64)>> {
    is(p, "VaryingValue").then(|| keys(p).map(|k| k.0)).flatten()
}
fn constant(p: &Obj) -> Option<f64> {
    if is(p, "VaryingValue") {
        let v: Vec<f64> = keys(p)?.0.iter().map(|k| k.1).collect();
        return Some(v.iter().sum::<f64>() / v.len().max(1) as f64);
    }
    number(p.indirect(0x4d01)?.1)
}
/// Points of a value that changes: the share of the length, the value.
fn keys(p: &Obj) -> Option<(Vec<(f64, f64)>, Interp)> {
    let mut v: Vec<(f64, f64)> = p.list(0x4e02).iter().filter_map(|c| Some((number(c.data(0x1a03)?)?, number(c.indirect(0x1a02)?.1)?))).take(100_000).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.dedup_by(|a, b| a.0 == b.0);
    let how = match p.weak(0x4e01) {
        Some(CONSTANT) => Interp::Hold,
        Some(LOG) => Interp::Linear,
        _ => Interp::Linear,
    };
    (!v.is_empty()).then_some((v, how))
}
/// The first clip of a segment.
fn leaf(o: &Obj, deep: usize) -> Option<&Obj> {
    if deep > 16 {
        return None;
    }
    match o {
        o if is(o, "SourceClip") => Some(o),
        o if is(o, "Sequence") => o.list(0x1001).iter().find_map(|x| leaf(x, deep + 1)),
        o if is(o, "OperationGroup") => o.list(0x0b02).iter().find_map(|x| leaf(x, deep + 1)),
        o if is(o, "EssenceGroup") => o.list(0x0501).iter().find_map(|x| leaf(x, deep + 1)),
        o if is(o, "Selector") => leaf(o.one(0x0f01)?, deep + 1),
        o if is(o, "Pulldown") => leaf(o.one(0x0d01)?, deep + 1),
        _ => None,
    }
}
/// The clip that is played at a time of a segment, and how far into it that is.
fn at_time<'o>(o: &'o Obj, at: Time, rate: (i64, i64), deep: usize) -> Option<(&'o Obj, Time)> {
    if deep > 16 {
        return None;
    }
    if is(o, "Sequence") {
        let mut from = Time::ZERO;
        let list = o.list(0x1001);
        for (i, c) in list.iter().enumerate() {
            let n = time(c.int(0x0202).unwrap_or(0).max(0), rate);
            if is(c, "Transition") {
                from = from - n;
                continue;
            }
            if at < from + n || i + 1 == list.len() {
                return at_time(c, at - from, rate, deep + 1);
            }
            from += n
        }
        return None;
    }
    if is(o, "SourceClip") { Some((o, at)) } else { Some((leaf(o, deep)?, at)) }
}
/// Slots of sound as tracks: those that are the channels of one become it. Pounce says it of its own documents; others say it with names ("Dialogue L" and
/// "Dialogue R"), or have tracks without names of their own for the channels of one recording, side by side.
fn joined(mut lines: Vec<Line>, imp: &mut Import) -> Vec<TrackDraft> {
    let mut out: Vec<TrackDraft> = vec![];
    while !lines.is_empty() {
        let n = match lines[0].mark {
            Some(m) => lines.iter().enumerate().take_while(|(k, l)| l.mark == Some(Mark { channel: *k as u64 + 1, ..m })).count(),
            None => {
                let l = &lines[0];
                let n = (0..l.heard.len()).filter(|k| matches!(l.heard[*k], In::One(_, 0))).map(|k| l.of[k] as usize).max().unwrap_or(1).min(WIDE as usize);
                if n <= lines.len() && lines[..n].iter().all(|l| l.mark.is_none()) && side_by_side(&lines[..n]) { n } else { 1 }
            }
        };
        let rest = lines.split_off(n.max(1).min(lines.len()));
        let mine = std::mem::replace(&mut lines, rest);
        let own = mine[0].mark;
        let whole = own.is_none_or(|m| m.channel == 1 && m.of == mine.len() as u64);
        // (without a word of ours: every channel in its place)
        let plain = |t: &TrackDraft| t.clips.iter().all(|c| c.channel_mode == 0 && c.channel_order.is_empty());
        let one = if mine.len() > 1 && whole { merged(&mine).filter(|t| own.is_some() || plain(t)) } else { None };
        match one {
            Some(mut t) => {
                let names: Vec<&str> = mine.iter().map(|l| l.out.track.name.as_str()).collect();
                match stem(&names) {
                    Some(s) => t.track.name = s.into(),
                    None if own.is_none() => imp.notes.assumed("tracks that play the channels of one recording, without names of their own: one track", names[0]),
                    None => {}
                }
                out.push(t)
            }
            None => out.extend(mine.into_iter().map(|l| alone(l, imp))),
        }
    }
    out.iter_mut().for_each(fades);
    out
}
/// Fades that Pounce wrote as transitions from and to nothing are fades of their clips again.
fn fades(t: &mut TrackDraft) {
    for cut in std::mem::take(&mut t.cuts) {
        let fade = cut.tr.kind == FADE;
        let s = schemas::clip_audio();
        // (what Pounce said beside it: the curve, and how much of the fade lies before and behind the clip, over cuts)
        let said = |c: &mut Clip, rise: bool| {
            let Some(v) = cut.tr.others.as_deref() else { return };
            let t = |k: &str| Time(v.get(k).and_then(|x| x.as_i64()).unwrap_or(0).clamp(0, 1 << 50));
            if let Some(k) = v.get("curve").and_then(|x| x.as_i64()).filter(|k| (0..5).contains(k)) {
                let _ = c.audio.set_f(s, if rise { "fade_in_curve" } else { "fade_out_curve" }, k as f32);
            }
            let part = Beyond { before: t("before"), after: t("after") };
            // (its length to the tick, where it is no whole unit and agrees with them to one)
            let len = t("len");
            let have = if rise { c.fade_in } else { c.fade_out };
            if len.0 > 0 && (len - have).abs() <= Time::SECOND / 1000 && len <= c.dur {
                if rise { c.fade_in = len } else { c.fade_out = len }
            }
            if rise && c.fade_in.0 > 0 {
                c.fade_in_part = part
            } else if !rise && c.fade_out.0 > 0 {
                c.fade_out_part = part
            }
        };
        match t.clips.iter_mut().find(|c| if cut.before.0 == 0 { c.start == cut.at } else { c.end() == cut.at && cut.after.0 == 0 }).filter(|_| fade) {
            Some(c) if cut.before.0 == 0 => {
                c.fade_in = cut.after;
                said(c, true)
            }
            Some(c) => {
                c.fade_out = cut.before;
                said(c, false)
            }
            None if fade => t.cuts.push(Cut { tr: Transition { kind: crate::transitions::AUDIO_FADE.into(), others: None, ..cut.tr }, ..cut }),
            None => t.cuts.push(cut),
        }
    }
}
/// "Dialogue L" and "Dialogue R", or "Dialogue 1", "Dialogue 2" and so on, are "Dialogue".
fn stem<'n>(names: &[&'n str]) -> Option<&'n str> {
    let numbered = |k: usize, n: &'n str| n.strip_suffix(&format!(" {}", k + 1));
    let sides = |k: usize, n: &'n str| n.strip_suffix([" L", " R"].get(k)?);
    let same = |f: &dyn Fn(usize, &'n str) -> Option<&'n str>| {
        let first = f(0, names.first()?)?;
        names.iter().enumerate().all(|(k, n)| f(k, n) == Some(first)).then_some(first)
    };
    (names.len() == 2).then(|| same(&sides)).flatten().or_else(|| same(&numbered))
}
/// Slots of a document of others that play all channels of one recording in their order: their names say that they are one track, or say nothing ("A1").
fn side_by_side(v: &[Line]) -> bool {
    let names: Vec<&str> = v.iter().map(|l| l.out.track.name.trim()).collect();
    let plain = |n: &&str| {
        let l = n.to_lowercase();
        let l = ["audio track", "audio", "track", "a"].iter().find_map(|w| l.strip_prefix(w)).unwrap_or(&l).trim().to_string();
        l.chars().all(|c| c.is_ascii_digit())
    };
    let called = stem(&names).is_some() || names.iter().all(plain);
    let order = |k: usize, l: &Line| l.heard.iter().zip(&l.of).all(|(h, of)| matches!(h, In::One(_, c) if *c == k) || k == 0 && *of <= 1);
    called && v.iter().enumerate().all(|(k, l)| order(k, l))
}
/// Slots of one track as that track: at every place one clip, of which each slot plays a channel or nothing. `None`: they go their own ways.
fn merged(v: &[Line]) -> Option<TrackDraft> {
    let s = schemas::clip_audio();
    let silent = |c: &Clip| !c.audio.animated("volume") && c.audio.float(s, "volume", Time::ZERO) <= -99.9;
    let mut all: Vec<(Time, usize, usize)> = v.iter().enumerate().flat_map(|(k, l)| l.out.clips.iter().enumerate().map(move |(i, c)| (c.start, k, i))).collect();
    all.sort();
    let mut t = v[0].out.clone();
    t.clips.clear();
    let mut end = Time(i64::MIN);
    for here in all.chunk_by(|a, b| a.0 == b.0) {
        let clip = |x: &(Time, usize, usize)| &v[x.1].out.clips[x.2];
        // (a slot that is silent is turned all the way down)
        let loud: Vec<_> = here.iter().filter(|x| !silent(clip(x))).collect();
        let loud = if loud.is_empty() { here.iter().collect() } else { loud };
        let first = clip(loud[0]);
        let alike = here.iter().all(|x| place_of(clip(x)) == place_of(first)) && loud.iter().all(|x| clip(x).audio == first.audio);
        if !alike || first.start < end {
            return None;
        }
        end = first.end();
        let mut places: Vec<Option<(In, u32)>> = vec![None; v.len()];
        // (beside a sound of several channels one of a single one is its only one)
        let several = loud.iter().any(|x| matches!(v[x.1].heard[x.2], In::One(..)));
        for x in &loud {
            let h = match v[x.1].heard[x.2] {
                In::Whole if several => In::One(clip(x).stream, 0),
                h => h,
            };
            places[x.1] = Some((h, v[x.1].of[x.2].max(1)))
        }
        let mut c = first.clone();
        (c.stream, c.channel_mode, c.channel_order) = routed(&places, first.stream)?;
        t.clips.push(c)
    }
    let mut cuts: Vec<Cut> = vec![];
    for c in v.iter().flat_map(|l| &l.out.cuts) {
        if !cuts.iter().any(|x| (x.at, x.before, x.after) == (c.at, c.before, c.after)) {
            cuts.push(c.clone())
        }
    }
    cuts.sort_by_key(|c| c.at);
    t.cuts = cuts;
    Some(t)
}
/// The stream, the mode and the order of channels of a clip whose slots play these.
fn routed(places: &[Option<(In, u32)>], stream: u32) -> Option<(u32, u8, Vec<u8>)> {
    let played: Vec<(In, u32)> = places.iter().flatten().copied().collect();
    let &(first, of) = played.first()?;
    if played.iter().any(|x| x.0 == In::Mix) {
        return played.iter().all(|x| x.0 == In::Mix).then_some((stream, 3, vec![]));
    }
    if first == In::Whole {
        return played.iter().all(|x| x.0 == In::Whole).then_some((stream, 0, vec![]));
    }
    let streams: Vec<u32> = played.iter().filter_map(|x| if let In::One(s, _) = x.0 { Some(s) } else { None }).collect();
    if streams.iter().any(|s| *s != streams[0]) {
        // every channel of every sound of the file, one behind the other
        let all = played.len() == places.len() && played.windows(2).all(|w| match (w[0].0, w[1].0) {
            (In::One(a, x), In::One(b, y)) => b == a && y == x + 1 || b == a + 1 && y == 0 && x as u32 + 1 == w[0].1,
            _ => false,
        });
        return (all && first == In::One(0, 0) && played.last().is_some_and(|l| matches!(l.0, In::One(_, k) if k as u32 + 1 == l.1))).then_some((ALL_STREAMS, 0, vec![]));
    }
    // one channel on both sides
    let both = places.len() > 1 && places[0].is_some() && places[1] == places[0] && places[2..].iter().all(Option::is_none);
    if both {
        return Some((stream, first.mode(), vec![]));
    }
    let mut order: Vec<usize> = places.iter().map(|p| p.and_then(|x| if let In::One(_, k) = x.0 { Some(k + 1) } else { None }).unwrap_or(0)).collect();
    order.resize(order.len().max(of as usize), 0);
    // (what lies behind the channels that there are is no place)
    let wide = played.iter().map(|x| x.1 as usize).max().unwrap_or(1);
    while order.len() > wide && order.last() == Some(&0) {
        order.pop();
    }
    Some((stream, 0, order_of(order)))
}
/// A slot that is a track by itself. One of a track of several that is not whole here plays on its own side.
fn alone(l: Line, imp: &mut Import) -> TrackDraft {
    let Some(m) = l.mark.filter(|m| m.of > 1) else { return l.out };
    let mut t = l.out;
    let s = schemas::clip_audio();
    for ((c, h), of) in t.clips.iter_mut().zip(&l.heard).zip(&l.of) {
        match h {
            In::One(_, k) if (m.channel as usize) <= *of as usize => {
                let mut order = vec![0usize; *of as usize];
                order[m.channel as usize - 1] = k + 1;
                (c.channel_mode, c.channel_order) = (0, order_of(order))
            }
            _ if m.of == 2 && !c.audio.animated("pan") && c.audio.float(s, "pan", Time::ZERO) == 0.0 => {
                // (what is panned to one side is 3 dB louder there)
                let _ = c.audio.set_f(s, "pan", if m.channel == 1 { -100.0 } else { 100.0 });
                if !c.audio.animated("volume") {
                    let v = c.audio.float(s, "volume", Time::ZERO);
                    let _ = c.audio.set_f(s, "volume", v - 3.0103);
                }
            }
            _ => {}
        }
    }
    imp.notes.approximated("channels of one track that go their own ways: a track each", &t.track.name);
    t
}
#[cfg(test)]
mod tests {
    use super::super::store::{Table, storage};
    use super::super::{cfb, model};
    use super::*;
    use crate::{ImportOptions, import};
    use std::sync::Arc;
    const R: FrameRate = FrameRate::new(25, 1);
    fn f(n: i64) -> Time {
        R.from_frame(n)
    }
    /// A timeline of one clip of pictures at 25 frames, ten frames in, forty long, with a straight speed map of these points (frame of the clip, of the
    /// source), as a document.
    fn document(map: &[(i64, i64)]) -> (Project, Id, Obj) {
        let mut p = Project::default();
        let dur = Time::SECOND * 100;
        let v = VideoStream { codec: "prores".into(), width: 320, height: 180, coded_w: 320, coded_h: 180, rate: R, frames: R.to_frame(dur), duration: dur, ..Default::default() };
        let m = p.add_media(MediaItem { name: "A.mov".into(), path: "/x/A.mov".into(), info: MediaInfo { video: vec![v], duration: dur, ..Default::default() }, ..Default::default() });
        let remap: Vec<RemapPoint> = map.iter().map(|(t, s)| RemapPoint::new(f(*t), f(*s))).collect();
        let c = Clip { id: p.new_id(), media: m, name: "A.mov".into(), start: f(10), dur: f(40), src_in: f(map.iter().map(|x| x.1).min().unwrap()), remap, ..Default::default() };
        let t = Track { id: p.new_id(), name: "V1".into(), kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() };
        let s = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 320, height: 180, video: vec![Arc::new(t)], ..Default::default() });
        let b = super::super::bytes(&p, p.seq(s).unwrap(), &mut crate::notes::Notes::default()).unwrap();
        let root = super::super::store::read(&Cfb::open(&b).unwrap(), &[0x0001]).unwrap();
        (p, s, root)
    }
    fn at(o: &mut Obj, pid: u16) -> &mut Obj {
        match o.props.get_mut(&pid) {
            Some(Prop::One(x)) => x,
            _ => panic!("{pid:x}"),
        }
    }
    fn mob<'o>(root: &'o mut Obj, class: &str) -> &'o mut Obj {
        let Some(Prop::Set(mobs)) = at(at(root, 0x0002), 0x3b03).props.get_mut(&0x1901) else { panic!("packages") };
        &mut mobs.iter_mut().find(|m| m.1.class == class_id(class)).unwrap().1
    }
    /// The time warp of the picture track.
    fn warp(root: &mut Obj) -> &mut Obj {
        let Some(Prop::List(slots)) = mob(root, "CompositionMob").props.get_mut(&0x4403) else { panic!("slots") };
        let s = slots.iter_mut().find(|s| s.one(0x4803).is_some_and(|x| kind(x) == Kind::Picture)).unwrap();
        let Some(Prop::List(parts)) = at(s, 0x4803).props.get_mut(&0x1001) else { panic!("parts") };
        parts.iter_mut().find(|x| is(x, "OperationGroup")).unwrap()
    }
    fn read_back(mut root: Obj) -> (Project, Clip) {
        root.put_prop(0x0001, Prop::One(Box::new(model::dictionary())));
        let mut t = Table::default();
        let k = model::model();
        let mut st = storage(&root, &mut t, &|pid| k.name(pid), &|pid| k.key(pid)).unwrap();
        st.items.push(("referenced properties".into(), cfb::Item::Stream(cfb::Content::Bytes(t.bytes()))));
        let mut w = std::io::Cursor::new(vec![]);
        cfb::write(&mut w, &st, auid("0d010201-0200-0000-060e-2b3403020101")).unwrap();
        let mut q = Project::default();
        let r = import(&mut q, &w.into_inner(), "aaf", &ImportOptions::default()).unwrap();
        let c = (*q.seq(r.sequences[0]).unwrap().video[0].clips[0]).clone();
        (q, c)
    }
    /// As Media Composer writes a speed that changes: a speed control of the source as long as all that the map reaches (from the unit of its lowest
    /// source), the ratio of the lengths, and where the source is at each point, in units from the front of that, straight from point to point; its
    /// parameter defined.
    #[test]
    fn a_speed_map_is_written_as_media_composer_writes_it() {
        let (_, _, mut root) = document(&[(0, 100), (20, 140), (40, 150)]);
        let dict = at(at(&mut root, 0x0002), 0x3b04);
        assert!(dict.set(0x2604).iter().any(|(k, _)| k.as_slice() == OFFSETS.as_slice()), "the parameter is not defined");
        let g = warp(&mut root);
        assert_eq!(g.weak(0x0b01), Some(SPEED));
        let map = param(g, OFFSETS).unwrap();
        assert_eq!((is(map, "VaryingValue"), map.weak(0x4e01)), (true, Some(auid("5b6c85a4-0ede-11d3-80a9-006008143e6f"))));
        assert_eq!(points(map).unwrap(), vec![(0.0, 0.0), (20.0, 40.0), (40.0, 50.0)]);
        assert_eq!(param(g, RATIO).and_then(constant), Some(0.8));
        let input = &g.list(0x0b02)[0];
        assert_eq!((is(input, "SourceClip"), input.int(0x0202), input.int(0x1201)), (true, Some(50), Some(100)));
    }
    /// A map is of the package that the clip plays; where its file begins elsewhere, the map goes along.
    #[test]
    fn a_speed_map_goes_where_its_file_is() {
        let (p, s, mut root) = document(&[(0, 100), (20, 140), (40, 150)]);
        let master = mob(&mut root, "MasterMob");
        let Some(Prop::List(slots)) = master.props.get_mut(&0x4403) else { panic!("slots") };
        at(&mut slots[0], 0x4803).put(0x1201, 30i64.to_le_bytes());
        let (_, d) = read_back(root);
        let c = &p.seq(s).unwrap().video[0].clips[0];
        let off: Vec<i64> = (0..40).map(|k| R.to_frame_round(d.source_time(c.start + f(k)) - c.source_time(c.start + f(k)))).collect();
        assert!(off.iter().all(|x| *x == 30), "{off:?}");
        assert_eq!(d.src_in, f(130));
    }
    /// A map that does not reach the ends of the clip goes on there as at its own ends (not as the source does beyond a map of Pounce, at its speed).
    #[test]
    fn a_speed_map_that_does_not_reach_the_ends() {
        let (_, _, mut root) = document(&[(0, 100), (10, 120), (30, 160), (40, 170)]);
        let map = super::super::store::Obj::clone(param(warp(&mut root), OFFSETS).unwrap());
        let g = warp(&mut root);
        let Some(Prop::List(params)) = g.props.get_mut(&0x0b03) else { panic!("parameters") };
        let mut inner = map.clone();
        let Some(Prop::List(v)) = inner.props.get_mut(&0x4e02) else { panic!("points") };
        v.retain(|c| ![0.0, 40.0].contains(&number(c.data(0x1a03).unwrap()).unwrap()));
        assert_eq!(v.len(), 2);
        params.iter_mut().filter(|p| p.guid(0x4c01) == Some(OFFSETS)).for_each(|p| *p = inner.clone());
        let (_, d) = read_back(root);
        let at = |k: i64| R.to_frame_round(d.source_time(d.start + f(k)));
        assert_eq!((d.remap.len(), at(0), at(10), at(30), at(39), R.to_frame_round(d.dur)), (4, 100, 120, 160, 178, 40));
    }
}
