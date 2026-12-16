//! Which media a timeline uses, also inside of its compounds, and which of them cannot be read. Nothing is decoded; each file is opened once.
use crate::job::{Finding, Level};
use pn_base::*;
use pn_media::{Fault, MediaError, There};
use pn_model::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// What the document asks for what lies under the path of an item.
pub struct Eyes;
impl Looker for Eyes {
    fn look(&self, m: &MediaItem, how: Looked) -> Lies {
        let (path, was) = (Path::new(&m.path), m.imported());
        let run = matches!(was.pictures(), Pictures::Run { .. });
        let new = || if run { names(&pn_media::new_beside(path, was)).join("/") } else { String::new() };
        let grew = m.replaced.as_ref().is_some_and(|r| r.grew().is_some());
        if (m.growing || grew) && !run {
            // a file that is still being written (media-growing), or was: as long as it is the same recording, what it holds now is taken up as it is, and is no
            // news; what cannot be read yet stays as it was. Once it is not written any more, what it grew into is read whole. Another recording under its name,
            // and one of which something is gone, are told as of every other item
            let last = m.recording();
            match pn_media::there(path, was, &m.source(), false, &|f| crate::import::facts(m, f)) {
                There::Imported if !grew => return Lies::Imported,
                There::Imported => return Lies::Replaced(Change::Other, was.clone(), String::new()),
                // (of the size and the ends that it had: what lies between may be more)
                x @ (There::Touched(_) | There::Other(_)) => {
                    let mut i = match x {
                        There::Touched(i) => pn_media::filled(path, &m.source(), &|f| crate::import::facts(m, f)).unwrap_or(i),
                        There::Other(i) => i,
                        _ => return Lies::Unknown,
                    };
                    if !pn_media::went_on(path, last, &i) {
                        return Lies::Replaced(Change::Other, i, String::new());
                    }
                    pn_media::mark_growing(path, &mut i);
                    return Lies::Replaced(Change::Grown, if m.growing { written(i) } else { i }, String::new());
                }
                There::Unknown | There::Broken(..) if m.growing => return Lies::Unknown,
                _ => {}
            }
        }
        match pn_media::there(path, was, &m.source(), how == Looked::Closely, &|f| crate::import::facts(m, f)) {
            There::Unknown => Lies::Unknown,
            There::Imported if new().is_empty() => Lies::Imported,
            There::Imported => Lies::Replaced(Change::Grown, was.clone(), new()),
            There::Touched(i) if new().is_empty() => Lies::Replaced(Change::Touched, i, String::new()),
            There::Touched(i) => Lies::Replaced(Change::Grown, i, new()),
            There::Other(i) if run => Lies::Replaced(Change::Members, i, new()),
            There::Other(i) => Lies::Replaced(Change::Other, i, String::new()),
            There::Broken(i, why) => Lies::Replaced(Change::Broken, i, why),
        }
    }
}
/// What a file that is still being written holds for certain: the last picture of a transport stream is ended by the end of the file, not
/// by the next one, and may not be whole yet.
fn written(mut i: MediaInfo) -> MediaInfo {
    if matches!(i.container.as_str(), "ts" | "mts") {
        if let Some(v) = i.video.first_mut().filter(|v| v.frames > 1) {
            v.frames -= 1;
            let d = v.rate.frame_dur();
            v.duration = (v.duration - d).max(Time::ZERO);
            i.duration = (i.duration - d).max(Time::ZERO);
        }
    }
    i
}
fn names(files: &[std::path::PathBuf]) -> Vec<&str> {
    files.iter().filter_map(|f| f.file_name()?.to_str()).collect()
}
/// What became of the pictures of an image sequence. Opens nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub pictures: usize,
    pub first: String,
    pub last: String,
    /// By their place in the sequence, with their names.
    pub missing: Vec<(i64, String)>,
    pub replaced: Vec<(i64, String)>,
    pub unreadable: Vec<(i64, String)>,
    /// Written to while they were open here: of the same size and ends.
    pub written: Vec<(i64, String)>,
    /// What lies beside it since it was imported.
    pub new: Vec<String>,
    /// Of another shape than the sequence: "q_0003.png (36 x 64)".
    pub shapes: Vec<(i64, String)>,
}
pub fn parts(m: &MediaItem) -> Option<Parts> {
    let Pictures::Run { first, frames, .. } = m.pictures() else { return None };
    let n = numbered::Numbered::any(Path::new(&m.path))?;
    let name = |i: i64| n.name(first + i);
    let mut o = Parts { pictures: frames as usize, first: name(0), last: name(frames as i64 - 1), ..Default::default() };
    let was = pn_media::remembered(Path::new(&m.path), m.imported());
    let now = if m.info.members.is_empty() { &was } else { &m.info.members };
    let written = m.replaced.as_ref().is_some_and(|r| r.change == Change::Written);
    for (i, (x, y)) in was.0.iter().zip(now.0.iter()).enumerate() {
        let one = (i as i64, name(i as i64));
        match () {
            _ if *y == 0 => o.missing.push(one),
            _ if Members::bad(*y) => o.unreadable.push(one),
            _ if !Members::same(*x, *y) => o.replaced.push(one),
            _ if written && x != y => o.written.push(one),
            _ => {}
        }
    }
    if let Some(r) = m.replaced.as_ref().filter(|r| matches!(r.change, Change::Members | Change::Grown) && !r.why.is_empty()) {
        o.new = r.why.split('/').map(str::to_string).collect();
    }
    let lost = |i: i64| o.missing.iter().chain(&o.unreadable).any(|x| x.0 == i);
    o.shapes = pn_media::other_shapes(Path::new(&m.path), &m.info).into_iter().filter(|x| !lost(x.0)).map(|(i, (w, h))| (i, format!("{} ({w} x {h})", name(i)))).collect();
    Some(o)
}
/// The pictures of sequences that the picture at `t` of a timeline shows, and that have another shape than theirs: in words.
pub fn shapes_at(p: &Project, s: &Sequence, t: Time) -> Vec<String> {
    let mut out = vec![];
    used(p, s, t, t + s.rate.frame_dur(), &mut |u| {
        let Some(m) = p.media.get(&u.clip.media).filter(|m| u.video && !m.offline) else { return };
        let (Pictures::Run { frames, .. }, Some(v)) = (m.pictures(), m.info.video.first()) else { return };
        let i = v.rate.to_frame(u.clip.source_time(u.range.0)).clamp(0, frames as i64 - 1);
        if let Some((_, (w, h))) = pn_media::other_shapes(Path::new(&m.path), &m.info).into_iter().find(|x| x.0 == i) {
            let name = numbered::Numbered::any(Path::new(&m.path)).map_or(String::new(), |n| pn_base::file_name(&n.path(first_of(m) + i).to_string_lossy()).to_string());
            let inside = u.inside.map_or(String::new(), |c| format!(" (inside clip:{} {})", c.id, c.name));
            out.push(format!("another shape: clip:{} {}{inside} shows {name}, which is {w} x {h} in a sequence of {} x {}: it lies whole in the middle of that", u.clip.id, u.clip.name, v.width, v.height));
        }
    });
    out
}
fn first_of(m: &MediaItem) -> i64 {
    if let Pictures::Run { first, .. } = m.pictures() { first } else { 0 }
}
/// "a, b, c and 4 more"
fn few(v: &[(i64, String)]) -> String {
    let more = if v.len() > 3 { format!(" and {} more", v.len() - 3) } else { String::new() };
    format!("{}{more}", v.iter().take(3).map(|x| x.1.as_str()).collect::<Vec<_>>().join(", "))
}
fn are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}
impl Parts {
    /// "q_0006.png is missing; q_0007.png is another one now"; empty = all are what they were.
    pub fn said(&self) -> String {
        let mut v = vec![];
        for (l, what) in [(&self.missing, "missing"), (&self.unreadable, "none that can be read"), (&self.replaced, if self.replaced.len() == 1 { "another one now" } else { "others now" })] {
            if !l.is_empty() {
                v.push(format!("{} {} {what}", few(l), are(l.len())))
            }
        }
        v.join("; ")
    }
}
/// The project as its files are now, as far as a range of a timeline uses them: for what begins later than it was asked for (a render in a queue).
pub fn as_it_is(p: &ProjectRef, s: &Sequence, a: Time, b: Time) -> ProjectRef {
    let mut ids = std::collections::BTreeSet::new();
    used(p, s, a, b, &mut |u| drop(ids.insert(u.clip.media)));
    let mut out = p.clone();
    for m in ids.iter().filter_map(|i| p.media.get(i)) {
        let gone = !m.proxy_path.is_empty() && !Path::new(&m.proxy_path).exists();
        if gone != m.proxy_gone && let Some(m) = Arc::make_mut(&mut out).media.get_mut(&m.id) {
            Arc::make_mut(m).proxy_gone = gone
        }
        let now = match Eyes.look(m, Looked::Glance) {
            Lies::Unknown => continue,
            Lies::Imported => None,
            Lies::Replaced(change, now, why) => Some(Replaced::found(m.replaced.as_deref(), change, now, m.imported(), why)),
        };
        // (that it was written to while it was open is known better by the document)
        let same = match (&now, &m.replaced) {
            (None, None) => true,
            (Some(a), Some(b)) => a.now == b.now,
            _ => false,
        };
        if !same && let Some(m) = Arc::make_mut(&mut out).media.get_mut(&m.id) {
            Arc::make_mut(m).becomes(now.map(Arc::new))
        }
    }
    out
}
/// Files that a range of a timeline is made of, as they are now: of the media on its tracks, also inside of compounds.
pub fn files_of(p: &Project, s: &Sequence, range: (i64, i64)) -> Vec<(String, Pictures, pn_media::Stamp)> {
    let mut out: Vec<(String, Pictures, pn_media::Stamp)> = vec![];
    let mut ids = std::collections::BTreeSet::new();
    used(p, s, s.rate.from_frame(range.0), s.rate.from_frame(range.1), &mut |u| drop(ids.insert(u.clip.media)));
    for m in ids.iter().filter_map(|i| p.media.get(i)) {
        out.extend(pn_media::stamp_as(Path::new(&m.path), m.pictures()).ok().map(|s| (m.path.clone(), m.pictures(), s)))
    }
    out
}
/// What is said of files that are others now than when a render began with them, where it could not hold them: its pictures may be of both. One that went away was
/// read to its end.
pub fn others(p: &Project, began: Vec<(String, Pictures, pn_media::Stamp)>, held: &pn_render::held::Held) -> Vec<String> {
    let mut all: Vec<(String, Pictures, pn_media::Stamp)> = began.into_iter().filter(|b| !held.has(&b.0)).collect();
    let opened = held.opened();
    all.extend(opened.into_iter().filter(|o| !all.iter().any(|b| b.0 == o.0)).collect::<Vec<_>>());
    let mut out: Vec<String> = vec![];
    for (path, how, was) in all {
        if pn_media::stamp_as(Path::new(&path), how).is_ok_and(|now| now != was) {
            let name = p.media.values().find(|m| m.path == path || m.proxy() == path).map_or_else(|| pn_base::file_name(&path).to_string(), |m| m.name.clone());
            out.push(format!("'{name}' became another file while this was rendered: its pictures and its sound may be of both"))
        }
    }
    out.sort();
    out.dedup();
    out
}
/// A medium of which the two states of one project know other recordings: its name.
pub fn another_in(a: &Project, b: &Project) -> Option<String> {
    a.media.values().find(|m| b.media.get(&m.id).is_some_and(|n| n.info.stamp() != m.info.stamp())).map(|m| m.name.clone())
}
/// The recordings that a clip on a track of `kind` shows or sounds from, as a number; also inside of it.
pub fn made_of(p: &Project, c: &Clip, kind: TrackKind) -> u64 {
    let of = |id: &Id| p.media.get(id).map_or(0, |m| m.info.stamp());
    let mut h = if c.kind == ClipKind::Media { of(&c.media) } else { 0 };
    used_inside(p, c, kind, &mut |u| h = hash64(&of(&u.clip.media).to_le_bytes(), h));
    h
}
/// Another file lies there now than the one that was imported, looked at closely.
pub fn another(m: &MediaItem) -> bool {
    matches!(Eyes.look(m, Looked::Closely), Lies::Replaced(c, ..) if c.another())
}
/// What is said of an item whose file is not the one that was imported; None: nothing is to be said.
pub fn replaced(m: &MediaItem) -> Option<String> {
    let r = m.replaced.as_ref().filter(|r| r.change.told() && !m.offline)?;
    Some(match r.change {
        Change::Written if matches!(m.pictures(), Pictures::Run { .. }) => {
            let p = parts(m).unwrap_or_default();
            format!("was written to while it was open here ({}): they have the same size and the same ends, what lies between may be another picture", few(&p.written))
        }
        Change::Written | Change::Touched | Change::Grown => "was written to while it was open here: it has the same length and the same ends, what lies between may be another recording".into(),
        Change::Broken => format!("is another file now than the one that was imported, and none that can be read: {}", r.why),
        Change::Members => {
            let p = parts(m).unwrap_or_default();
            format!("is not the sequence that was imported: of its {} pictures {}", p.pictures, p.said())
        }
        Change::Other => {
            let d = crate::relink::differences(&r.imported, &r.now);
            let what = if d.is_empty() { "the same length and kind, another content".into() } else { d.join(", ") };
            format!("is another recording now than the one that was imported: {what}")
        }
    })
}
/// A clip that reaches behind the end of its media, or of which it has nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Behind {
    pub clip: Id,
    pub clip_name: String,
    pub media: Id,
    /// Its sound.
    pub sound: bool,
    /// Where the media ends; None: it has no picture, or no sound.
    pub end: Option<Time>,
    /// Until where it is used.
    pub until: Time,
    /// The picture goes on, or the sound was no longer when it was imported: it is told, and no mistake by itself.
    pub soft: bool,
}
impl Behind {
    pub fn by(&self) -> Time {
        self.end.map_or(Time::ZERO, |e| self.until - e)
    }
    /// "clip:5 a.mp4 (sound)"
    pub fn shown(&self) -> String {
        format!("clip:{} {}{}", self.clip, self.clip_name, if self.sound { " (sound)" } else { "" })
    }
}
/// How long the sound of a movie may end before its picture without a word: cameras do that.
const TAIL: Time = Time(FLICKS / 2);
/// What a clip asks of its media and is not there, as far as it uses it (`until`). `frame`: of its timeline.
pub fn reaches(m: &MediaItem, c: &Clip, sound: bool, until: Time, frame: Time) -> Option<Behind> {
    // nobody ever read it
    if m.offline || m.info.container.is_empty() && m.info.file_size == 0 && m.info.fingerprint == 0 || m.info.is_still() && !sound {
        return None;
    }
    let of = |i: &MediaInfo| -> Option<Option<Time>> {
        let known = |t: Time| (t.0 > 0).then_some(t);
        if sound {
            let a = i.audio.get(c.stream as usize).or(i.audio.first())?;
            Some(known(a.duration).map(|d| a.start + d))
        } else {
            let v = i.video.get(c.stream as usize).or(i.video.first())?;
            Some(known(v.duration).or_else(|| (v.frames > 0 && v.rate.fps() > 0.0).then(|| v.rate.from_frame(v.frames))))
        }
    };
    let at = |end| Behind { clip: c.id, clip_name: c.name.clone(), media: m.id, sound, end, until, soft: false };
    let Some(end) = of(&m.info) else { return Some(at(None)) };
    let end = end?;
    let of_media = m.info.video.first().filter(|v| v.rate.fps() > 0.0).map_or(Time(FLICKS / 20), |v| v.rate.frame_dur());
    let slack = of_media.max(frame.mul_f64(c.speed.abs().max(1.0)));
    // the pictures of a sequence can be counted: a whole one more is behind the end (a little less of it is how the times are rounded)
    let counted = m.info.container == "image_sequence" && !sound;
    if until <= end + slack - if counted { Time(slack.0 / 1000) } else { Time::ZERO } {
        return None;
    }
    // what was not there when it was imported is not what the replacement took
    let was = m.replaced.as_ref().and_then(|r| of(&r.imported)).flatten();
    let shortened = was.is_some_and(|w| until.min(w) > end + slack);
    let picture = m.info.video.first().map_or(Time::ZERO, |v| v.duration);
    let soft = sound && !shortened && until <= picture + slack;
    (!soft || until > end + TAIL).then(|| Behind { soft, ..at(Some(end)) })
}
/// A clip of `m` that uses it until `until` surely asks nothing of it that is not there (`reaches` finds nothing), whatever stream it plays: what is
/// known of a clip at a glance. `sound`: it may be one of sound.
fn within(m: &MediaItem, until: Time, sound: bool) -> bool {
    if m.offline || m.info.container.is_empty() && m.info.file_size == 0 && m.info.fingerprint == 0 || m.info.is_still() && !sound {
        return true;
    }
    let known = |t: Time| (t.0 > 0).then_some(t);
    // the end of every stream of the kind that it may play (none known of one of them: it is not sure)
    let ends: Vec<Option<Time>> = match sound {
        true => m.info.audio.iter().map(|a| known(a.duration).map(|d| a.start + d)).collect(),
        false => m.info.video.iter().map(|v| known(v.duration).or_else(|| (v.frames > 0 && v.rate.fps() > 0.0).then(|| v.rate.from_frame(v.frames)))).collect(),
    };
    !ends.is_empty() && ends.iter().all(|e| e.is_some_and(|e| until <= e))
}
/// The time of its media that a clip uses while [a, b) of its timeline shows.
fn uses(c: &Clip, (a, b): (Time, Time)) -> (Time, Time) {
    let (x, y) = if c.freeze || c.remap.len() > 1 { c.source_range() } else { (c.source_time(a.max(c.start)), c.source_time((b.min(c.end()) - Time(1)).max(c.start))) };
    (x.min(y), x.max(y) + Time(1))
}
/// Every clip of a project that asks more of a media item than there is, in the timelines they lie on.
pub fn behind_of(p: &Project, media: Id) -> Vec<(Id, Behind)> {
    let mut out = vec![];
    let Some(m) = p.media.get(&media) else { return out };
    // (of timelines that are not read, those with a clip of it that may use more of it than there is, at a glance)
    for s in p.sequences.using_to(media, |until, picture| !within(m, until, !picture)) {
        for t in s.tracks().filter(|t| t.kind != TrackKind::Subtitle) {
            for c in t.clips.iter().filter(|c| c.enabled && c.kind == ClipKind::Media && c.media == media) {
                let (x, y) = c.source_range();
                out.extend(reaches(m, c, t.kind == TrackKind::Audio, x.max(y), s.rate.frame_dur()).map(|b| (s.id, b)));
            }
        }
    }
    out
}
/// What the picture at `t` of a timeline asks of its media and is behind their end: where that is, and by how much; with the compound it is inside of.
pub fn behind_at(p: &Project, s: &Sequence, t: Time) -> Vec<(Behind, Option<(Id, String)>)> {
    let mut out = vec![];
    let frame = s.rate.frame_dur();
    used(p, s, t, t + frame, &mut |u| {
        let Some(m) = p.media.get(&u.clip.media).filter(|_| u.video) else { return };
        // (of speed points what this picture shows, not all that the clip uses)
        let until = u.clip.source_time(u.range.0).max(u.clip.source_time((u.range.1 - Time(1)).max(u.range.0))) + Time(1);
        out.extend(reaches(m, u.clip, false, until, frame).filter(|b| b.end.is_some()).map(|b| (b, u.inside.map(|c| (c.id, c.name.clone())))));
    });
    out
}
/// What is to be said of the media that [a, b) of a timeline uses and that are not as they were imported (`replaced`), end before they are used up
/// (`short`), are none that can be read or have nothing of what is asked of them (`broken`). With `pictures` off only the sound counts.
pub fn changed(p: &Project, s: &Sequence, a: Time, b: Time, pictures: bool) -> Vec<Finding> {
    /// What is used of it, and where it is used first.
    struct Use {
        at: Time,
        inside: Option<(Id, String)>,
        /// Each with where it begins, and whether that part is in [a, b).
        behind: Vec<(Behind, Time, bool)>,
    }
    let mut of: std::collections::BTreeMap<Id, Use> = Default::default();
    used(p, s, a, b, &mut |u| {
        if u.video && !pictures {
            return;
        }
        let Some(m) = p.media.get(&u.clip.media) else { return };
        // (all of a clip counts, also where the range or a compound cuts it)
        let (x, y) = u.clip.source_range();
        let behind = reaches(m, u.clip, !u.video, x.max(y), s.rate.frame_dur());
        if behind.is_none() && replaced(m).is_none() {
            return;
        }
        let e = of.entry(u.clip.media).or_insert_with(|| Use { at: u.at, inside: u.inside.map(|c| (c.id, c.name.clone())), behind: vec![] });
        e.at = e.at.min(u.at);
        if let Some(b) = behind {
            let here = b.end.is_none() || reaches(m, u.clip, !u.video, uses(u.clip, u.range).1, s.rate.frame_dur()).is_some();
            // (in a compound it is where that begins to show it)
            let from = b.end.filter(|_| u.inside.is_none()).and_then(|end| pn_audio::offline::on_timeline(u.clip, end, b.until)).map_or(u.at, |r| r.0);
            match e.behind.iter_mut().find(|x| x.0 == b) {
                Some(x) => x.2 |= here,
                None => e.behind.push((b, from, here)),
            }
        }
    });
    let mut out: Vec<Finding> = vec![];
    for (id, u) in of {
        let Some(m) = p.media.get(&id) else { continue };
        let text = replaced(m);
        let change = m.replaced.as_ref().filter(|_| text.is_some()).map(|r| r.change);
        let inside = u.inside.as_ref().map_or(String::new(), |(id, n)| format!(" (inside clip:{id} {n})"));
        let who = format!("'{}' (media:{id}){inside}", m.name);
        let set = format!("media_relink(op=set, id=media:{id}, path={}) makes it the one of this project", m.path);
        let mut say = |kind, level, text: String, behind: &[&(Behind, Time, bool)]| {
            let mut f = Finding::new(kind, level, text);
            f.count = behind.len().max(1);
            f.names = std::iter::once(m.name.clone()).chain(behind.iter().map(|b| b.0.shown())).take(10).collect();
            f.at = if behind.is_empty() { vec![u.at.secs()] } else { behind.iter().take(50).map(|b| b.1.secs()).collect() };
            out.push(f);
        };
        let list = |v: &[&(Behind, Time, bool)], each: &dyn Fn(&Behind) -> String| {
            let more = if v.len() > 5 { format!(" and {} more", v.len() - 5) } else { String::new() };
            v.iter().take(5).map(|b| each(&b.0)).collect::<Vec<_>>().join(", ") + &more
        };
        let (none, short): (Vec<_>, Vec<_>) = u.behind.iter().partition(|b| b.0.end.is_none());
        let (soft, short): (Vec<_>, Vec<_>) = short.into_iter().partition(|b| b.0.soft);
        // (what is not in the range is said, and does not keep it from being rendered)
        let grave = |v: &[&(Behind, Time, bool)]| if v.iter().any(|b| b.2) { Level::Error } else { Level::Warning };
        let by = |b: &Behind| format!("{} reaches {:.2} s behind its end at {} ({} is used)", b.shown(), b.by().secs(), b.end.unwrap_or_default().clock(), b.until.clock());
        match (change, &text) {
            (Some(Change::Broken), Some(t)) => say("broken", Level::Error, format!("{who} {t}. Look at it; {set}"), &[]),
            // (its pictures are findings of their own, see `sequences`)
            (Some(c), Some(t)) if c != Change::Members => {
                let (kind, level) = match () {
                    _ if !none.is_empty() => ("broken", Level::Error),
                    _ if !short.is_empty() => ("short", grave(&short)),
                    _ => ("replaced", Level::Warning),
                };
                let mut more = String::new();
                if let Some(b) = short.iter().max_by_key(|b| b.0.until).filter(|_| none.is_empty()) {
                    more = format!("; it ends at {} and is used until {}: {}", b.0.end.unwrap_or_default().clock(), b.0.until.clock(), list(&short, &by));
                } else if !none.is_empty() {
                    more = format!("; {}", list(&none, &|b| format!("{} has no {}", b.shown(), if b.sound { "sound" } else { "picture" })));
                }
                say(kind, level, format!("{who} {t}{more}. Look at it; {set}"), if none.is_empty() { &short } else { &none })
            }
            _ => {
                if !none.is_empty() {
                    let t = list(&none, &|b| format!("{} has no {}", b.shown(), if b.sound { "sound" } else { "picture" }));
                    say("broken", Level::Error, format!("{who} is not what these clips were made of: {t}; media_relink(op=set) another file, or remove them"), &none)
                }
                if let Some(b) = short.iter().max_by_key(|b| b.0.until) {
                    let (end, until) = (b.0.end.unwrap_or_default().clock(), b.0.until.clock());
                    say("short", grave(&short), format!("{who} ends at {end} and is used until {until}: {}; its last picture stands there and nothing is heard. Trim them, or media_relink(op=set) a longer file", list(&short, &by)), &short)
                }
            }
        }
        if let Some(b) = soft.first().filter(|_| change != Some(Change::Broken)) {
            let end = b.0.end.unwrap_or_default().clock();
            say("short", Level::Warning, format!("the sound of {who} ends at {end}, before its picture: {}; it is silent from there", list(&soft, &by)), &soft)
        }
    }
    // sound that belongs to a picture since both were heard
    let mut seen = std::collections::BTreeSet::new();
    used(p, s, a, b, &mut |u| {
        let Some(m) = p.media.get(&u.clip.media).filter(|m| !m.synced.is_empty() && seen.insert(m.id)) else { return };
        for x in m.synced.iter().filter(|x| p.media.get(&x.media).is_some_and(|o| x.stale(m, o))) {
            let other = p.media.get(&x.media).map_or("", |o| &o.name);
            let mut f = Finding::new("replaced", Level::Warning, format!("'{other}' (media:{}) was put under '{}' (media:{}) by the sound of another recording and is not laid with it any more: media_sync(op=attach) finds its place again", x.media, m.name, m.id));
            (f.count, f.names, f.at) = (1, vec![m.name.clone()], vec![u.at.secs()]);
            out.push(f);
        }
    });
    out.sort_by_key(|f| std::cmp::Reverse(f.level));
    out
}
/// What is to be said of image sequences that [a, b) of a timeline shows: pictures that are missing or none that can be read (`missing`), others
/// (`replaced`), new beside it (`grown`). `conceal`: a neighbour may stand in.
pub fn sequences(p: &Project, s: &Sequence, a: Time, b: Time, conceal: bool) -> Vec<Finding> {
    let mut of: std::collections::BTreeMap<Id, (Vec<(Time, Time)>, Time, Option<(Id, String)>)> = Default::default();
    used(p, s, a, b, &mut |u| {
        if !u.video || !p.media.get(&u.clip.media).is_some_and(|m| !m.offline && matches!(m.pictures(), Pictures::Run { .. })) {
            return;
        }
        let e = of.entry(u.clip.media).or_insert_with(|| (vec![], u.at, u.inside.map(|c| (c.id, c.name.clone()))));
        e.0.push(uses(u.clip, u.range));
        e.1 = e.1.min(u.at);
    });
    let mut out = vec![];
    for (id, (ranges, at, inside)) in of {
        let Some((m, o)) = p.media.get(&id).and_then(|m| Some((m, parts(m)?))) else { continue };
        let rate = m.imported().video.first().map_or(FrameRate::new(24, 1), |v| v.rate);
        let shown = |i: i64| ranges.iter().any(|(x, y)| rate.from_frame(i) < (*y).max(*x + Time(1)) && rate.from_frame(i + 1) > *x);
        let inside = inside.as_ref().map_or(String::new(), |(id, n)| format!(" (inside clip:{id} {n})"));
        let who = format!("'{}' (media:{id}){inside}", m.name);
        let mut say = |kind, level, text: String, n: usize, names: Vec<String>| {
            let mut f = Finding::new(kind, level, text);
            f.count = n;
            f.names = std::iter::once(m.name.clone()).chain(names).take(10).collect();
            f.at = vec![at.secs()];
            out.push(f)
        };
        let gone: Vec<(i64, String)> = o.missing.iter().chain(&o.unreadable).cloned().collect();
        if !gone.is_empty() {
            let used = gone.iter().any(|g| shown(g.0));
            let level = if used && !conceal { Level::Error } else { Level::Warning };
            let then = match (used, conceal) {
                (false, _) => "they are not shown here",
                (_, true) => "a neighbour stands in for them",
                _ => "a neighbour stands in for them, and a render fails unless it may conceal damage (damaged=conceal)",
            };
            let of = Parts { replaced: vec![], ..o.clone() };
            // (what was taken without them cannot be taken so again)
            let was = pn_media::remembered(Path::new(&m.path), m.imported());
            let known = gone.iter().all(|g| was.0.get(g.0 as usize).is_some_and(|x| *x == 0 || Members::bad(*x)));
            let or = if known { "or trim the clips that show them".into() } else { format!("or media_relink(op=set, id=media:{id}, path={}) takes the sequence as it is", m.path) };
            say("missing", level, format!("of the {} pictures of {who} {}: {then}. Put them back, {or}", o.pictures, of.said()), gone.len(), gone.iter().map(|x| x.1.clone()).collect())
        }
        if !o.shapes.is_empty() {
            let level = if o.shapes.iter().any(|x| shown(x.0)) { Level::Warning } else { Level::Info };
            let size = m.info.video.first().map_or(String::new(), |v| format!("{} x {}", v.width, v.height));
            let (n, names) = (o.shapes.len(), o.shapes.iter().map(|x| x.1.clone()).collect());
            say("shape", level, format!("of the {} pictures of {who} {} {} of another shape than its {size}: {} whole in the middle of that, with nothing around", o.pictures, few(&o.shapes), are(n), if n == 1 { "it lies" } else { "they lie" }), n, names)
        }
        if !o.replaced.is_empty() {
            let of = Parts { missing: vec![], unreadable: vec![], ..o.clone() };
            say("replaced", Level::Warning, format!("of the {} pictures of {who} {}. Look at them; media_relink(op=set, id=media:{id}, path={}) makes them those of this project", o.pictures, of.said(), m.path), o.replaced.len(), o.replaced.iter().map(|x| x.1.clone()).collect())
        }
        if !o.new.is_empty() {
            let v: Vec<(i64, String)> = o.new.iter().map(|n| (0, n.clone())).collect();
            say("grown", Level::Info, format!("{} {} beside {who} and {} no part of it; media_relink(op=set, id=media:{id}, path={}) takes the sequence as it is now", few(&v), if v.len() == 1 { "lies" } else { "lie" }, are(v.len()), m.path), v.len(), o.new.clone())
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.level));
    out
}
/// A media clip that is used.
pub struct Used<'a> {
    pub clip: &'a Clip,
    /// The clip lies on a video track.
    pub video: bool,
    /// Where it begins to be used, in time of the timeline that was asked about.
    pub at: Time,
    /// What is used of it, in time of the timeline it lies on.
    pub range: (Time, Time),
    /// The clip of that timeline it is inside of.
    pub inside: Option<&'a Clip>,
}
/// Every media clip that shows or sounds in [a, b) of a timeline.
pub fn used<'a>(p: &'a Project, s: &'a Sequence, a: Time, b: Time, f: &mut dyn FnMut(Used<'a>)) {
    tracks(p, s, None, None, (a, b), &|t| t, None, 0, f)
}
/// The same inside of one clip (on a track of `kind`), in time of its timeline.
pub fn used_inside<'a>(p: &'a Project, c: &'a Clip, kind: TrackKind, f: &mut dyn FnMut(Used<'a>)) {
    if matches!(c.kind, ClipKind::Compound | ClipKind::Multicam) {
        nested(p, c, kind, (c.start, c.end()), &|t| t, c, 0, f)
    }
}
/// `kind`: only tracks of sound, or only the others. `angle`: the one track that a multicam clip shows.
#[allow(clippy::too_many_arguments)]
fn tracks<'a>(
    p: &'a Project,
    s: &'a Sequence,
    kind: Option<TrackKind>,
    angle: Option<u32>,
    (a, b): (Time, Time),
    outer: &dyn Fn(Time) -> Time,
    inside: Option<&'a Clip>,
    depth: usize,
    f: &mut dyn FnMut(Used<'a>),
) {
    for (list, sound) in [(&s.video, false), (&s.audio, true)] {
        if kind.is_some_and(|k| (k == TrackKind::Audio) != sound) {
            continue;
        }
        let one = angle.map(|x| x as usize).filter(|x| *x < list.len());
        let solo = list.iter().any(|t| t.solo);
        for (i, t) in list.iter().enumerate() {
            if !one.map_or(!t.muted && (!solo || t.solo), |x| x == i) {
                continue;
            }
            for c in t.clips.iter().filter(|c| c.enabled && c.start < b && c.end() > a) {
                let r = (c.start.max(a), c.end().min(b));
                match c.kind {
                    ClipKind::Media => f(Used { clip: c, video: !sound, at: outer(r.0), range: r, inside }),
                    ClipKind::Compound | ClipKind::Multicam => nested(p, c, t.kind, r, outer, inside.unwrap_or(c), depth, f),
                    _ => {}
                }
            }
        }
    }
}
/// What is used of the timeline inside of `c` while [a, b) of it shows.
#[allow(clippy::too_many_arguments)]
fn nested<'a>(
    p: &'a Project,
    c: &'a Clip,
    kind: TrackKind,
    (a, b): (Time, Time),
    outer: &dyn Fn(Time) -> Time,
    inside: &'a Clip,
    depth: usize,
    f: &mut dyn FnMut(Used<'a>),
) {
    let Some(q) = p.seq(c.sequence).filter(|_| depth < MAX_NESTING) else { return };
    let plain = !c.freeze && c.remap.len() < 2;
    let (x, y) = if plain {
        // what begins where the clip ends is not shown: rounding must not reach it
        const ROUNDING: Time = Time(8);
        let k = c.speed.abs();
        let (u, v) = if c.reverse { (c.end() - b, c.end() - a) } else { (a - c.start, b - c.start) };
        (c.src_in + u.mul_f64(k) + ROUNDING, c.src_in + v.mul_f64(k) - ROUNDING)
    } else {
        let (x, y) = c.source_range();
        (x, y.max(x + Time(1)))
    };
    let back = |t: Time| {
        let at = match (plain, c.reverse) {
            (true, false) => c.start + (t - c.src_in).mul_f64(1.0 / c.speed.abs().max(1e-9)),
            _ => a,
        };
        outer(at.max(a).min(b - Time(1)))
    };
    tracks(p, q, Some(kind), (c.kind == ClipKind::Multicam).then_some(c.angle), (x, y), &back, Some(inside), depth + 1, f)
}
/// A media item that is used and cannot be read.
pub struct Gone {
    /// 0: the project has no such item.
    pub media: Id,
    pub name: String,
    pub fault: Fault,
    pub why: String,
    /// Each place: when, and the compound it is inside of.
    pub at: Vec<(Time, Option<(Id, String)>)>,
}
impl Gone {
    /// "a.mov (inside clip:38 Nest)" where it is nowhere else.
    pub fn shown(&self) -> String {
        match self.at.iter().find_map(|x| x.1.as_ref()).filter(|_| self.at.iter().all(|x| x.1.is_some())) {
            Some((id, name)) => format!("{} (inside clip:{id} {name})", self.name),
            None => self.name.clone(),
        }
    }
}
/// Opens every file once.
#[derive(Default)]
pub struct Reach(HashMap<(String, Pictures), Option<MediaError>>);
impl Reach {
    /// Why a media item cannot be read.
    pub fn fault(&mut self, m: &MediaItem) -> Option<MediaError> {
        let e = self.0.entry((m.path.clone(), m.pictures())).or_insert_with(|| pn_media::reach_as(Path::new(&m.path), m.pictures()).err()).clone();
        // its file came back, the project still counts it as gone
        e.or_else(|| m.offline.then(|| MediaError::new(Fault::Missing, "offline in this project; relink it")))
    }
    /// The media that [a, b) of a timeline uses and that cannot be read, in the order of their first place.
    pub fn gone(&mut self, p: &Project, s: &Sequence, a: Time, b: Time) -> Vec<Gone> {
        let mut out: Vec<Gone> = vec![];
        used(p, s, a, b, &mut |u| {
            let m = p.media.get(&u.clip.media);
            let Some(e) = m.map_or_else(|| Some(MediaError::new(Fault::Missing, "it is not in the project any more")), |m| self.fault(m))
            else {
                return;
            };
            let place = (u.at, u.inside.map(|c| (c.id, c.name.clone())));
            let id = m.map_or(0, |m| m.id);
            let name = m.map_or_else(|| u.clip.name.clone(), |m| m.name.clone());
            match out.iter_mut().find(|g| g.media == id && g.name == name) {
                Some(g) => g.at.push(place),
                None => out.push(Gone { media: id, name, fault: e.fault, why: e.text, at: vec![place] }),
            }
        });
        for g in &mut out {
            g.at.sort_by_key(|x| x.0)
        }
        out
    }
}
/// What cannot be read, as findings. What helps is different: look for the file, mount the volume, give the permission.
pub fn findings(gone: &[Gone]) -> Vec<Finding> {
    let mut out = vec![];
    for (kind, fault, what) in [
        ("offline", Fault::Missing, "media items are offline: {}; relink them"),
        ("offline", Fault::NotMounted, "media items are not available, their volume is not mounted: {}"),
        ("forbidden", Fault::Forbidden, "media items must not be read, there is no permission: {}"),
        ("offline", Fault::Unreadable, "media items cannot be read: {}"),
    ] {
        let known = [Fault::Missing, Fault::NotMounted, Fault::Forbidden];
        // whatever else it is, it cannot be read
        let of: Vec<&Gone> = gone.iter().filter(|g| g.fault == fault || fault == Fault::Unreadable && !known.contains(&g.fault)).collect();
        if of.is_empty() {
            continue;
        }
        let shown = of.iter().take(3).map(|g| g.shown()).collect::<Vec<_>>().join(", ");
        let mut f = Finding::new(kind, Level::Error, format!("{} {}", of.len(), what.replace("{}", &shown)));
        f.count = of.len();
        f.names = of.iter().map(|g| g.name.clone()).take(10).collect();
        let mut at: Vec<f64> = of.iter().flat_map(|g| g.at.iter().map(|x| x.0.secs())).collect();
        at.sort_by(f64::total_cmp);
        at.dedup();
        f.at = at.into_iter().take(50).collect();
        out.push(f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::tmp;
    use std::time::{Duration, Instant};
    fn wav(p: &Path, level: f32) {
        let v: Vec<f32> = (0..48000).map(|i| level * (i as f32 * 0.05).sin()).collect();
        pn_media::write_wav(p, 48000, 1, 16, &v).unwrap();
    }
    fn png(p: &Path, v: u8) {
        pn_media::save_image(p, &pn_media::Image { w: 16, h: 16, px: vec![[v as f32 / 255.0, 0.0, 0.0, 1.0]; 256], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    /// Nobody asks anything of the document: a picture that is asked for finds that its file was replaced, and from that moment everything else
    /// is told of it, the sound too.
    #[test]
    fn a_picture_that_finds_another_file_tells_the_sound() {
        let d = tmp("reached-tells");
        let (pic, snd) = (d.join("a.png"), d.join("a.wav"));
        png(&pic, 255);
        wav(&snd, 0.5);
        let e = crate::Engine::new();
        let (m, n) = e
            .doc
            .edit("import", "", |p| Ok((p.add_media(crate::import::item(&pic)?), p.add_media(crate::import::item(&snd)?))))
            .unwrap();
        e.frames.source(&pic.to_string_lossy(), 0).unwrap();
        std::fs::remove_file(&pic).unwrap();
        png(&pic, 20);
        wav(&d.join("b.wav"), 0.1);
        std::fs::rename(d.join("b.wav"), &snd).unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            e.frames.source(&pic.to_string_lossy(), 0).unwrap();
            let p = e.doc.snapshot();
            if p.media[&m].replaced.is_some() {
                assert!(p.media[&n].replaced.is_some(), "the sound follows with it");
                break;
            }
            assert!(Instant::now() < end, "nobody was told");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
