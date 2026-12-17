//! What somebody looked at of a clip for people, plates and screens (`privacy`). Covers are made for the pictures that were looked at; a clip that shows others since (a trim, a slip, another angle,
//! another recording in its place) may show somebody there, and nobody knows: also one in which there was nobody to cover. The clip keeps what was looked at, for each kind of thing by itself, and
//! whoever edits, checks or delivers it asks here how many of its pictures nobody has looked at, and which of its covers hide nothing.
use crate::model::*;
use crate::shown::{Even, FrameTimes};
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What is looked for, as `privacy` names it.
pub const KINDS: [&str; 3] = ["faces", "plates", "screens"];
/// Between pictures that are no farther apart than this nobody comes and goes: above 40 a second every second one is looked at.
pub const CLOSE: Time = Time(Time::SECOND.0 / 20);
/// What was looked at of a clip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looked {
    pub kinds: Vec<Kind>,
}
/// Where one kind of thing was looked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kind {
    /// One of `KINDS`.
    pub kind: String,
    /// From one time of the recording to another, of the timeline inside of a clip, or of the keys of a composition: what was really looked at, whatever of it the clip shows.
    pub parts: Vec<[Time; 2]>,
    /// Which recording it was and how it was read, or what lay inside: a hash, as text.
    pub of: String,
}
/// Pictures of a clip that nobody has looked at.
#[derive(Clone, Debug, PartialEq)]
pub struct Unseen {
    pub clip: Id,
    pub name: String,
    /// The timeline that it is on, where that is not the one that was asked for: it lies inside of one of its clips.
    pub inside: Id,
    /// Frames of its timeline, the first of them, and the end of the last.
    pub frames: i64,
    pub from: Time,
    pub to: Time,
    /// For what nobody has looked there.
    pub kinds: Vec<&'static str>,
    /// Something in it is covered.
    pub covered: bool,
    /// It was covered by a version that did not write down what was looked at.
    pub unknown: bool,
}
/// Something in the clip is to be covered, whether its covers hide it now or not.
pub fn covered(c: &Clip) -> bool {
    c.grade.iter().flat_map(|g| &g.nodes).any(crate::edit::is_cover)
}
/// Somebody asked who is seen in it.
pub fn concerns(c: &Clip) -> bool {
    c.looked.is_some() || covered(c)
}
/// What a cover hides: `person:1, plate:2` is a face and a plate.
pub fn kinds_of(n: &Node) -> impl Iterator<Item = &'static str> + use<'_> {
    n.hides.split(", ").filter(|e| !e.is_empty()).map(|e| match e.split(':').next() {
        Some("plate") => KINDS[1],
        Some("screen" | "maybe") => KINDS[2],
        _ => KINDS[0],
    })
}
/// The covers of a clip that hide nothing: switched off, alone or with what they stand in; set aside with the whole grade of a multicam clip; or the picture comes out of the graph on a way around
/// them (a layer over them that takes the source, another output).
pub fn open(c: &Clip) -> Vec<&Node> {
    let Some(g) = c.grade.as_ref().filter(|_| covered(c)) else { return vec![] };
    let flat = crate::edit::compound::flat(g);
    let hides = |n: &Node| c.own_grade().is_some() && flat.node(n.id).is_some_and(|n| n.enabled) && !around(&flat, n.id);
    g.nodes.iter().filter(|n| crate::edit::is_cover(n) && !hides(n)).collect()
}
/// The covers of a clip that hide what they are there for.
pub fn hiding(c: &Clip) -> Vec<&Node> {
    let off: Vec<Id> = open(c).iter().map(|n| n.id).collect();
    c.grade.iter().flat_map(|g| &g.nodes).filter(|n| crate::edit::is_cover(n) && !off.contains(&n.id)).collect()
}
/// The source comes out of a graph without going through this node.
fn around(g: &Grade, node: Id) -> bool {
    let (mut todo, mut done) = (vec![g.output], vec![node]);
    while let Some(i) = todo.pop() {
        if done.contains(&i) {
            continue;
        }
        let Some(n) = g.node(i).filter(|_| i != 0) else { return true };
        done.push(i);
        // (one that is off hands on what comes to it first)
        let reads = if n.enabled { n.inputs.len() } else { 1 };
        todo.extend(n.inputs.iter().take(reads));
        if n.inputs.is_empty() {
            todo.push(0)
        }
    }
    false
}
fn text(h: u64) -> String {
    format!("{h:016x}")
}
fn hash(v: &impl Serialize, h: u64) -> u64 {
    hash64(&serde_json::to_vec(v).unwrap_or_default(), h)
}
/// A recording by what is in it: a copy of the file elsewhere is the same one.
fn file(m: &MediaItem) -> (u64, u64, u64) {
    let i = &m.info;
    (i.file_size, if i.fingerprint != 0 { i.fingerprint } else { i.mtime_ns as u64 }, i.others)
}
fn recording(m: &MediaItem, stream: u32) -> u64 {
    hash(&(file(m), stream, &m.decode), 0x6c6f)
}
/// What a clip is of. (A photo of an album that is turned takes its covers along, and nobody new is in it: its file is all.)
fn of(p: &Project, s: Option<&Sequence>, c: &Clip) -> String {
    let photo = s.is_some_and(|s| s.album) && c.kind == ClipKind::Media;
    text(match p.media.get(&c.media).filter(|_| photo) {
        Some(m) => hash(&file(m), 0x7068),
        None => what(p, c, 0, 0),
    })
}
/// A timeline by what its pictures are made of; of one that has angles the angle alone.
fn inside(p: &Project, s: &Sequence, angle: Option<usize>, mut h: u64, deep: usize) -> u64 {
    // (of a grade what moves the picture, and what is covered: colours show nobody new)
    let lies = |g: &Grade| -> Vec<Node> { g.nodes.iter().filter(|n| crate::edit::is_cover(n) || crate::edit::moves_picture(n)).map(|n| Node { pos: [0.0; 2], inputs: vec![], label: String::new(), ..n.clone() }).collect() };
    let plain = |c: &Clip| Clip { grade: c.grade.as_ref().map(|g| Arc::new(Grade { nodes: lies(g), ..Default::default() })).filter(|g| !g.nodes.is_empty()), shared: String::new(), shares_beside: None, name: String::new(), label: Default::default(), note: String::new(), markers: vec![], flags: vec![], by_ai: Default::default(), link: 0, role: String::new(), looked: None, versions: vec![], ..c.clone() };
    h = hash(&(s.width, s.height, s.rate, &s.scaling, s.grade.as_ref().map(|g| lies(g)), &s.fx), h);
    for t in s.video.iter().enumerate().filter(|(i, _)| angle.is_none_or(|a| a == *i)).map(|x| x.1) {
        h = hash(&(t.muted && angle.is_none(), t.solo && angle.is_none(), &t.fx), h);
        for c in &t.clips {
            h = hash(&plain(c), h);
            h = what(p, c, h, deep + 1)
        }
    }
    h
}
fn what(p: &Project, c: &Clip, h: u64, deep: usize) -> u64 {
    // (a timeline that is inside of itself is refused elsewhere)
    if deep > 32 {
        return h;
    }
    match c.kind {
        ClipKind::Media => p.read_by(c).map_or(h, |m| hash(&recording(&m, c.stream), h)),
        ClipKind::Compound | ClipKind::Multicam => {
            let angle = (c.kind == ClipKind::Multicam).then_some(c.angle as usize);
            p.seq(c.sequence).map_or(h, |s| inside(p, s, angle, hash(&c.angle, h), deep))
        }
        ClipKind::Comp => p.comp(c.comp).map_or(h, |g| {
            let files: Vec<u64> = g.all_nodes().iter().filter_map(|n| p.media.get(&n.media)).map(|m| recording(m, 0)).collect();
            hash(&(&**g, files), h)
        }),
        _ => h,
    }
}
/// The frames of a recording that is shown with pictures between two of them.
fn mixed(p: &Project, c: &Clip) -> Option<Even> {
    let m = p.read_by(c).filter(|m| c.kind == ClipKind::Media && c.retime != RetimeMode::Nearest && m.decode.pulldown == 0)?;
    let v = m.info.video.get(c.stream as usize).or(m.info.video.first()).filter(|v| !v.vfr && v.rate.fps() > 0.0)?;
    Some(Even { rate: v.rate, count: if v.frames > 0 { v.frames } else { i64::MAX } })
}
/// What a clip shows at a time of its timeline: the time of its source (of a composition that of its keys), and that of the picture that is mixed with it.
fn at(p: &Project, c: &Clip, mixed: Option<&Even>, t: Time) -> (Time, Option<Time>) {
    if c.kind == ClipKind::Comp {
        return (c.local_time(t), None);
    }
    let x = p.shown(c, TrackKind::Video, t);
    let other = mixed.map(|e| (e, x.mix(e))).filter(|(_, m)| m.other != m.frame && m.weight > 0.02).map(|(e, m)| e.start(m.other));
    (x.t, other)
}
/// Is it in one of these parts?
fn within(parts: &[[Time; 2]], t: Time) -> bool {
    let i = parts.partition_point(|r| r[0] <= t);
    i > 0 && t < parts[i - 1][1]
}
/// Parts in their order, those as one that touch each other.
fn joined(mut v: Vec<[Time; 2]>) -> Vec<[Time; 2]> {
    v.sort();
    let mut out: Vec<[Time; 2]> = vec![];
    for x in v {
        match out.last_mut() {
            Some(l) if x[0] <= l[1] => l[1] = l[1].max(x[1]),
            _ => out.push(x),
        }
    }
    out
}
/// When a clip is seen on its timeline, with what the transitions at its ends show of it beyond them: from the first time to just before the second.
fn seen(t: &Track, i: usize) -> (Time, Time) {
    let c = &t.clips[i];
    let on = |h: Option<&Transition>| h.filter(|h| !h.off && h.dur.0 > 0).map(|h| (h.dur.mul_f64(h.align as f64), h.dur));
    let before = t.adjacent_prev(i).and_then(|_| on(c.head.as_ref())).map_or(Time::ZERO, |h| h.0);
    let after = t.adjacent_next(i).and_then(|n| on(n.head.as_ref())).map_or(Time::ZERO, |h| h.1 - h.0);
    (c.start - before, (c.end() + after).max(c.start + Time(1)))
}
/// The frames of the timeline in which that is.
fn frames(rate: FrameRate, (from, to): (Time, Time)) -> (i64, i64) {
    let a = rate.to_frame(crate::transition::frame_from(rate, from));
    (a, rate.to_frame(to - Time(1)).max(a))
}
/// The time of a frame, as far as the clip is seen then.
fn time_of(rate: FrameRate, n: i64, (from, to): (Time, Time)) -> Time {
    rate.from_frame(n).clamp(from, to - Time(1))
}
fn find(s: &Sequence, clip: Id) -> Option<(&TrackRef, usize)> {
    s.video.iter().find_map(|t| Some((t, t.index_of(clip)?)))
}
/// The first and the last time of its source that a clip shows, whatever the rate of its timeline is: who looks at it looks at all that lies between them.
pub fn edges(p: &Project, s: &Sequence, clip: Id) -> Option<[Time; 2]> {
    let (t, i) = find(s, clip)?;
    let (from, to) = seen(t, i);
    let (a, b) = (at(p, &t.clips[i], None, from).0, at(p, &t.clips[i], None, to - Time(1)).0);
    Some([a.min(b), a.max(b)])
}
impl Looked {
    /// Who looked for these kinds of things in these parts of what a clip is of.
    pub fn at(p: &Project, s: &Sequence, clip: Id, kinds: &[&str], parts: &[[Time; 2]]) -> Option<Looked> {
        let of = of(p, Some(s), s.clip(clip)?);
        Some(Looked { kinds: KINDS.iter().filter(|k| kinds.contains(k)).map(|k| Kind { kind: k.to_string(), parts: parts.to_vec(), of: of.clone() }).collect() })
    }
    /// The same of who looked at every so manieth of the finished pictures.
    pub fn finished(p: &Project, s: &Sequence, clip: Id, kinds: &[&str], every: i64) -> Option<Looked> {
        let (t, i) = find(s, clip)?;
        let c = &t.clips[i];
        let span = seen(t, i);
        let (from, to) = frames(s.rate, span);
        let rate = match c.kind {
            ClipKind::Media => p.read_by(c).and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first()).map(|v| v.rate)),
            ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map(|s| s.rate),
            _ => None,
        };
        let rate = rate.filter(|r| r.fps() > 0.0).unwrap_or(s.rate);
        let mixed = mixed(p, c);
        let picture = |t: Time| [rate.snap_down(t), rate.from_frame(rate.to_frame(t) + 1)];
        let mut v: Vec<[Time; 2]> = (from..=to).step_by(every.max(1) as usize).flat_map(|n| { let (a, b) = at(p, c, mixed.as_ref(), time_of(s.rate, n, span)); [Some(a), b] }).flatten().map(picture).collect();
        v.sort();
        // (what lies between two of them that are close to each other)
        for i in 1..v.len() {
            if v[i][0] - v[i - 1][0] <= CLOSE {
                v[i - 1][1] = v[i - 1][1].max(v[i][0])
            }
        }
        Looked::at(p, s, clip, kinds, &joined(v))
    }
    /// As if somebody had looked for faces in everything that a clip shows now.
    pub fn now(p: &Project, s: &Sequence, clip: Id) -> Option<Looked> {
        let l = Looked::finished(p, s, clip, &KINDS[..1], 1)?;
        let all = l.kinds[0].parts.first().zip(l.kinds[0].parts.last()).map(|(a, b)| [a[0], b[1]])?;
        Looked::at(p, s, clip, &KINDS[..1], &[all])
    }
    pub fn kind(&self, k: &str) -> Option<&Kind> {
        self.kinds.iter().find(|x| x.kind == k)
    }
    /// What was looked for now in place of what was known of it, beside what is known of the other kinds.
    pub fn and(&self, now: &Looked) -> Looked {
        Looked { kinds: KINDS.iter().filter_map(|k| now.kind(k).or(self.kind(k)).cloned()).collect() }
    }
    /// What was looked at now beside all that was looked at before.
    pub fn more(&self, now: &Looked) -> Looked {
        let both = |a: &Kind, b: &Kind| Kind { parts: joined(a.parts.iter().chain(&b.parts).copied().collect()), ..b.clone() };
        let of = |k: &&str| match (self.kind(k), now.kind(k)) {
            (Some(a), Some(b)) if a.of == b.of => Some(both(a, b)),
            (a, b) => b.or(a).cloned(),
        };
        Looked { kinds: KINDS.iter().filter_map(of).collect() }
    }
}
/// For what a clip was looked at, or has covers, with what is known of it.
fn asked(c: &Clip) -> Vec<(&'static str, Option<&Kind>)> {
    let known = |k: &str| c.looked.as_ref().and_then(|l| l.kind(k));
    let covers: Vec<&str> = c.grade.iter().flat_map(|g| &g.nodes).flat_map(kinds_of).collect();
    KINDS.iter().map(|k| (*k, known(k))).filter(|(k, l)| l.is_some() || covers.contains(k)).collect()
}
/// What of a clip nobody has looked at, as long as there is something.
pub fn unseen(p: &Project, s: &Sequence, clip: Id) -> Option<Unseen> {
    unseen_in(p, s, clip, (Time(i64::MIN), Time::MAX))
}
/// The same of what is seen of it from one time of its timeline to another.
fn unseen_in(p: &Project, s: &Sequence, clip: Id, range: (Time, Time)) -> Option<Unseen> {
    let (t, i) = find(s, clip)?;
    let c = &t.clips[i];
    let asked = asked(c);
    let span = seen(t, i);
    let shown = (span.0.max(range.0), span.1.min(range.1));
    if asked.is_empty() || shown.0 >= shown.1 {
        return None;
    }
    let (from, to) = frames(s.rate, shown);
    let say = |frames: i64, a: i64, b: i64, kinds: Vec<&'static str>, unknown: bool| Unseen { clip, name: c.name.clone(), inside: 0, frames, from: s.rate.from_frame(a), to: s.rate.from_frame(b + 1), kinds, covered: covered(c), unknown };
    let (now, mixed) = (of(p, Some(s), c), mixed(p, c));
    let shows: Vec<(i64, (Time, Option<Time>))> = (from..=to).map(|n| (n, at(p, c, mixed.as_ref(), time_of(s.rate, n, span)))).collect();
    let (mut open, mut kinds, mut old) = (std::collections::BTreeSet::new(), vec![], vec![]);
    for (k, l) in asked {
        let Some(l) = l else {
            old.push(k);
            continue;
        };
        let had = |t: Time| l.of == now && within(&l.parts, t);
        let new: Vec<i64> = shows.iter().filter(|(_, (t, other))| !had(*t) || other.is_some_and(|o| !had(o))).map(|x| x.0).collect();
        if !new.is_empty() {
            kinds.push(k)
        }
        open.extend(new)
    }
    if let Some((a, b)) = open.first().zip(open.last()) {
        return Some(say(open.len() as i64, *a, *b, kinds, false));
    }
    let still = c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.info.is_still());
    (!old.is_empty() && !still).then(|| say(to - from + 1, from, to, old, true))
}
/// How far beyond its ends a clip can be shown, at most so many frames of this rate: as far as it was looked at. One that nobody has asked about: all of it.
pub fn beyond(p: &Project, c: &Clip, rate: FrameRate, (before, after): (i64, i64)) -> (i64, i64) {
    let asked = asked(c);
    if asked.is_empty() {
        return (before, after);
    }
    let (now, mixed) = (self::of(p, None, c), mixed(p, c));
    let known = |t: Time| {
        let (t, other) = at(p, c, mixed.as_ref(), t);
        asked.iter().all(|(_, l)| l.is_some_and(|l| l.of == now && within(&l.parts, t) && other.is_none_or(|o| within(&l.parts, o))))
    };
    let far = |most: i64, t: &dyn Fn(i64) -> Time| (1..=most).take_while(|k| known(t(*k))).count() as i64;
    (far(before, &|k| c.start - rate.from_frame(k)), far(after, &|k| c.end() + rate.from_frame(k - 1)))
}
/// Timelines inside of each other, as deep as they are looked into.
const DEEP: usize = 8;
/// A clip that is seen: its timeline, and from when to when it is seen there.
pub type Shown<'a> = (&'a Sequence, &'a ClipRef, (Time, Time));
/// Every clip that is seen between two times of a timeline, also those inside of its compound clips and in the angles that its multicam clips show.
pub fn each<'a>(p: &'a Project, s: &'a Sequence, from: Time, to: Time) -> Vec<Shown<'a>> {
    fn go<'a>(p: &'a Project, s: &'a Sequence, angle: Option<usize>, (from, to): (Time, Time), deep: usize, out: &mut Vec<Shown<'a>>) {
        let solo = angle.is_none() && s.video.iter().any(|t| t.solo);
        let on = |k: usize, t: &Track| angle.map_or(!t.muted && (!solo || t.solo), |a| a == k);
        for t in s.video.iter().enumerate().filter(|(k, t)| on(*k, t)).map(|x| x.1) {
            for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| c.enabled) {
                let span = seen(t, i);
                let shown = (span.0.max(from), span.1.min(to));
                if shown.0 >= shown.1 {
                    continue;
                }
                out.push((s, c, shown));
                let Some(q) = p.seq(c.sequence).filter(|_| c.is_nested() && deep < DEEP) else { continue };
                let (a, b) = frames(s.rate, shown);
                let times: Vec<Time> = (a..=b).map(|n| at(p, c, None, time_of(s.rate, n, span)).0).collect();
                if let Some((x, y)) = times.iter().min().zip(times.iter().max()) {
                    go(p, q, (c.kind == ClipKind::Multicam).then_some(c.angle as usize), (*x, q.rate.from_frame(q.rate.to_frame(*y) + 1)), deep + 1, out)
                }
            }
        }
    }
    let mut out = vec![];
    go(p, s, None, (from, to), 0, &mut out);
    out
}
/// The clips of a timeline that show what nobody has looked at, in the order of their beginnings: those that are seen between two times, and what is seen of them then.
pub fn all_unseen(p: &Project, s: &Sequence, from: Time, to: Time) -> Vec<Unseen> {
    let mut v: Vec<Unseen> = vec![];
    for (q, c, shown) in each(p, s, from, to).into_iter().filter(|x| concerns(x.1)) {
        let Some(u) = unseen_in(p, q, c.id, shown) else { continue };
        match v.iter_mut().find(|x| x.clip == u.clip) {
            // (a timeline that lies in several clips)
            Some(x) => x.frames = x.frames.max(u.frames),
            None => v.push(Unseen { inside: if q.id == s.id { 0 } else { q.id }, ..u }),
        }
    }
    v.sort_by_key(|u| (u.inside, u.from, u.clip));
    v
}
/// One of these timelines lies inside of a clip.
fn holds(p: &Project, c: &Clip, timelines: &[Id], deep: usize) -> bool {
    let nested = matches!(c.kind, ClipKind::Compound | ClipKind::Multicam) && deep < 32;
    nested && (timelines.contains(&c.sequence) || p.seq(c.sequence).is_some_and(|s| s.video.iter().flat_map(|t| &t.clips).any(|k| holds(p, k, timelines, deep + 1))))
}
/// What an edit made clips that were looked at show that nobody has looked at, and that they did not show before. Told at once.
pub fn since(before: &Project, after: &Project) -> Vec<(Id, Unseen)> {
    let mut out = vec![];
    let mut tell = |s: &Sequence, c: &ClipRef| {
        // (what was covered before this was written down says nothing new)
        let Some(u) = c.looked.as_ref().and_then(|_| unseen(after, s, c.id)).filter(|u| !u.unknown) else { return };
        let was = before.seq(s.id).and_then(|b| unseen(before, b, c.id)).filter(|w| !w.unknown).map_or(0, |w| w.frames);
        if u.frames > was && !out.iter().any(|x: &(Id, Unseen)| x.1.clip == c.id) {
            out.push((s.id, u))
        }
    };
    let files = after.media.iter().any(|(k, m)| before.media.get(k).is_some_and(|o| !Arc::ptr_eq(o, m)));
    let mut timelines = vec![];
    for s in after.sequences.changed(&before.sequences) {
        let was = before.sequences.get(&s.id);
        for t in &s.video {
            let old = was.and_then(|b| b.track(t.id));
            if old.is_some_and(|o| Arc::ptr_eq(o, t)) {
                continue;
            }
            // (a transition of the next clip shows more of this one)
            let near = |i: usize| t.clips.get(i + 1).filter(|n| n.head.is_some());
            for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| c.looked.is_some()) {
                let same = |x: &ClipRef| was.and_then(|b| b.clip(x.id)).is_some_and(|o| Arc::ptr_eq(o, x));
                if !same(c) || near(i).is_some_and(|n| !same(n)) {
                    tell(s, c)
                }
            }
        }
        timelines.push(s.id)
    }
    let comps = !after.comps.is_empty();
    if files || comps || timelines.iter().any(|t| before.sequences.contains_key(t)) {
        // (clips that show what lies inside of them, or a recording that is another one now)
        let with: Vec<SequenceRef> = after.sequences.loaded().map(|x| x.1.clone()).collect();
        for s in with {
            let shows = |c: &Clip| match c.kind {
                ClipKind::Media => files && after.media.get(&c.media).zip(before.media.get(&c.media)).is_some_and(|(a, b)| !Arc::ptr_eq(a, b)),
                ClipKind::Compound | ClipKind::Multicam => files || comps || holds(after, c, &timelines, 0),
                ClipKind::Comp => true,
                _ => false,
            };
            s.video.iter().flat_map(|t| &t.clips).filter(|c| c.looked.is_some() && shows(c)).for_each(|c| tell(&s, c))
        }
    }
    out
}
