//! What a timeline is at a glance (`Glance`), of its text when it is not read: what lists, bins, counts and the notes of an opening look at of all
//! timelines, without reading those that are not read.
use super::value_end;
use pn_base::Id;
use std::ops::Range;

/// What a timeline is at a glance: what lists, bins, counts and the notes of an opening look at of all timelines (`Timelines::glances`). Of a timeline
/// that is not read it is read from its text once and kept beside it, in every state that shares it, and the timeline stays unread; of one that is read it
/// is what it is now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glance {
    pub id: Id,
    pub name: String,
    pub bin: Id,
    pub rate: pn_base::FrameRate,
    pub width: u32,
    pub height: u32,
    pub pixels: Option<crate::pixels::Pixels>,
    pub multicam: bool,
    pub album: bool,
    pub off: bool,
    pub drop_frame: bool,
    /// Where its last clip ends (`Sequence::duration`).
    pub duration: pn_base::Time,
    /// Its tracks of pictures, of sound and of subtitles.
    pub tracks: [usize; 3],
    /// Its clips, and those of them that are on tracks of pictures.
    pub clips: usize,
    pub pictures: usize,
    /// Its markers that are on.
    pub marks: usize,
}
impl Glance {
    pub fn of(s: &crate::model::Sequence) -> Glance {
        Glance {
            id: s.id,
            name: s.name.clone(),
            bin: s.bin,
            rate: s.rate,
            width: s.width,
            height: s.height,
            pixels: s.pixels,
            multicam: s.multicam,
            album: s.album,
            off: s.off,
            drop_frame: s.drop_frame,
            duration: s.duration(),
            tracks: [s.video.len(), s.audio.len(), s.subs.len()],
            clips: s.tracks().map(|t| t.clips.len()).sum(),
            pictures: s.video.iter().map(|t| t.clips.len()).sum(),
            marks: s.markers.iter().filter(|m| !m.off).count(),
        }
    }
    /// The frame as it is stored (`Sequence::stored`).
    pub fn stored(&self) -> (u32, u32) {
        (self.pixels.map_or(self.width, |p| p.columns), self.height)
    }
    /// Its frames (`Sequence::frame_count`).
    pub fn frame_count(&self) -> i64 {
        crate::model::frames_of(self.rate, self.duration)
    }
}
/// How much a timeline has: for whoever says how large a film is (`Timelines::counts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub tracks: usize,
    pub clips: usize,
    /// Effects of pictures and of sound on clips.
    pub effects: usize,
    /// Nodes of the grades of clips.
    pub nodes: usize,
}
impl Counts {
    pub(super) fn of(s: &crate::model::Sequence) -> Counts {
        let clips = || s.tracks().flat_map(|t| &t.clips);
        Counts {
            tracks: s.tracks().count(),
            clips: clips().count(),
            effects: clips().map(|c| c.fx.len() + c.afx.len()).sum(),
            nodes: clips().filter_map(|c| c.grade.as_ref()).map(|g| g.nodes.len()).sum(),
        }
    }
    /// Of its text as this version writes it. None: it is written otherwise.
    pub(super) fn of_text(text: &str) -> Option<Counts> {
        let mut n = Counts::default();
        for (_, r) in members(text, 0)?.into_iter().filter(|m| matches!(m.0, "video" | "audio" | "subs")) {
            for t in items(text, r.start)? {
                n.tracks += 1;
                let Some(c) = members(text, t.start)?.into_iter().find(|m| m.0 == "clips") else { continue };
                for c in items(text, c.1.start)? {
                    n.clips += 1;
                    let one = &text[c.clone()];
                    if !["\"fx\"", "\"afx\"", "\"grade\""].iter().any(|w| one.contains(w)) {
                        continue;
                    }
                    for (k, v) in members(text, c.start)? {
                        match k {
                            "fx" | "afx" => n.effects += items(text, v.start)?.len(),
                            "grade" if text.as_bytes()[v.start] == b'{' => {
                                for (_, v) in members(text, v.start)?.into_iter().filter(|m| m.0 == "nodes") {
                                    n.nodes += items(text, v.start)?.len()
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Some(n)
    }
}
/// What a clip shows and uses of other things: media (`comp::use_counts`), timelines and compositions (`comp::timelines_of`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipUse {
    pub id: Id,
    pub link: Id,
    pub media: Id,
    /// It uses nothing but its medium (`comp::uses_its_medium_alone`).
    pub plain: bool,
    /// Its media, those of its takes and the pictures of its transitions, effects and grades (`transition::pictures`).
    pub all: Vec<Id>,
    /// Its compositions: its own, those of its effects and of its transitions.
    pub comps: Vec<Id>,
    /// The timeline that it is, if it is one (compound, multicam).
    pub nests: Id,
    /// It lies on a track of pictures.
    pub picture: bool,
    /// It may read its medium otherwise than the medium says (`Clip::input`).
    pub own_reading: bool,
    /// Until where it uses its medium (the end of `Clip::source_range`).
    pub until: pn_base::Time,
}
impl ClipUse {
    pub(crate) fn of(c: &crate::model::Clip) -> ClipUse {
        ClipUse {
            id: c.id,
            link: c.link,
            media: c.media,
            plain: crate::comp::uses_its_medium_alone(c),
            all: c.all_media().chain(crate::transition::pictures(c)).collect(),
            comps: [c.comp].into_iter().chain(c.fx.iter().map(|f| f.comp)).filter(|i| *i != 0).chain(c.transition_comps()).collect(),
            nests: if c.is_nested() { c.sequence } else { 0 },
            picture: false,
            own_reading: c.input.is_own(),
            until: { let (a, b) = c.source_range(); a.max(b) },
        }
    }
    /// Of the text of a clip as this version writes it. What names anything but its medium and its timeline (takes, transitions, compositions, the
    /// matte of a node, a second picture of an effect: `transition::pictures`) is read as a clip, the rest by those alone.
    fn of_text(t: &str) -> Option<(ClipUse, pn_base::Time)> {
        // (and speed points: where it uses its medium to is read of the clip)
        const MORE: [&str; 7] = ["\"takes\"", "\"head\"", "\"tail\"", "\"comp\"", "\"matte\"", "\"ofx:", "\"remap\""];
        if MORE.iter().any(|w| t.contains(w)) {
            let c: crate::model::Clip = serde_json::from_str(t).ok()?;
            return Some((ClipUse::of(&c), c.end()));
        }
        #[derive(serde::Deserialize)]
        #[serde(default)]
        struct Light {
            id: Id,
            link: Id,
            media: Id,
            kind: crate::model::ClipKind,
            sequence: Id,
            start: pn_base::Time,
            dur: pn_base::Time,
            src_in: pn_base::Time,
            speed: f64,
            freeze: bool,
        }
        impl Default for Light {
            fn default() -> Light {
                let c = crate::model::Clip::default();
                Light { id: c.id, link: c.link, media: c.media, kind: c.kind, sequence: c.sequence, start: c.start, dur: c.dur, src_in: c.src_in, speed: c.speed, freeze: c.freeze }
            }
        }
        let l: Light = serde_json::from_str(t).ok()?;
        let nested = crate::model::Clip { kind: l.kind, ..Default::default() }.is_nested();
        let all = if l.media != 0 { vec![l.media] } else { vec![] };
        let own_reading = t.contains("\"input\"");
        let (a, b) = crate::model::Clip { src_in: l.src_in, dur: l.dur, speed: l.speed, freeze: l.freeze, ..Default::default() }.source_range();
        let until = a.max(b);
        Some((ClipUse { id: l.id, link: l.link, media: l.media, plain: true, all, comps: vec![], nests: if nested { l.sequence } else { 0 }, picture: false, own_reading, until }, l.start + l.dur))
    }
}
/// A timeline at a glance, with what its clips use.
pub(crate) struct Light {
    pub glance: Glance,
    pub clips: Vec<ClipUse>,
}
impl Light {
    pub(super) fn of(s: &crate::model::Sequence) -> Light {
        let picture = |t: &crate::model::Track| t.kind == crate::model::TrackKind::Video;
        Light { glance: Glance::of(s), clips: s.tracks().flat_map(|t| t.clips.iter().map(move |c| ClipUse { picture: picture(t), ..ClipUse::of(c) })).collect() }
    }
    /// Of its text as this version writes it, without reading it. None: it is written otherwise.
    pub(super) fn of_text(text: &str) -> Option<Light> {
        let one = |r: &Range<usize>| &text[r.clone()];
        let mut g = Glance::default();
        let mut clips = vec![];
        for (k, r) in members(text, 0)? {
            let v = one(&r);
            match k {
                "id" => g.id = serde_json::from_str(v).ok()?,
                "name" => g.name = serde_json::from_str(v).ok()?,
                "bin" => g.bin = serde_json::from_str(v).ok()?,
                "rate" => g.rate = serde_json::from_str(v).ok()?,
                "width" => g.width = serde_json::from_str(v).ok()?,
                "height" => g.height = serde_json::from_str(v).ok()?,
                "pixels" => g.pixels = serde_json::from_str(v).ok()?,
                "multicam" => g.multicam = serde_json::from_str(v).ok()?,
                "album" => g.album = serde_json::from_str(v).ok()?,
                "off" => g.off = serde_json::from_str(v).ok()?,
                "drop_frame" => g.drop_frame = serde_json::from_str(v).ok()?,
                "markers" => {
                    #[derive(serde::Deserialize)]
                    struct Mark {
                        #[serde(default)]
                        off: bool,
                    }
                    g.marks = serde_json::from_str::<Vec<Mark>>(v).ok()?.iter().filter(|m| !m.off).count()
                }
                "video" | "audio" | "subs" => {
                    for t in items(text, r.start)? {
                        g.tracks[if k == "video" { 0 } else if k == "audio" { 1 } else { 2 }] += 1;
                        let Some(c) = members(text, t.start)?.into_iter().find(|m| m.0 == "clips") else { continue };
                        let mut end = pn_base::Time::ZERO;
                        for c in items(text, c.1.start)? {
                            let (u, e) = ClipUse::of_text(one(&c))?;
                            clips.push(ClipUse { picture: k == "video", ..u });
                            end = e;
                            g.clips += 1;
                            g.pictures += (k == "video") as usize
                        }
                        // (a track ends where its last clip does: `Track::end`)
                        g.duration = g.duration.max(end)
                    }
                }
                _ => {}
            }
        }
        Some(Light { glance: g, clips })
    }
}
/// Whether `f` says yes of a text of a JSON text: every text that is a value is shown to it with its key and the key of the object around that (of a
/// list, the key of the list; "" where there is none), as it is written there (with its escapes).
pub(crate) fn any_text(text: &str, f: &mut dyn FnMut(&str, &str, &str) -> bool) -> bool {
    let b = text.as_bytes();
    let mut stack: Vec<(bool, &str)> = vec![];
    let (mut want_key, mut i) = (false, 0);
    while i < b.len() {
        match b[i] {
            b'{' => {
                stack.push((true, ""));
                want_key = true;
            }
            b'[' => stack.push((false, stack.last().map_or("", |x| x.1))),
            b'}' | b']' => {
                stack.pop();
                want_key = false
            }
            b',' => want_key = stack.last().is_some_and(|x| x.0),
            b'"' => {
                let Some(end) = string_end(b, i) else { return false };
                let s = &text[i + 1..end - 1];
                if want_key {
                    want_key = false;
                    if let Some(x) = stack.last_mut() {
                        x.1 = s
                    }
                } else {
                    let n = stack.len();
                    let (key, around) = (stack.last().map_or("", |x| x.1), if n > 1 { stack[n - 2].1 } else { "" });
                    if f(key, around, s) {
                        return true;
                    }
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1
    }
    false
}
fn ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1
    }
    i
}
/// Where the text that begins at `i` (its quote) ends.
fn string_end(b: &[u8], mut i: usize) -> Option<usize> {
    let mut escaped = false;
    i += 1;
    while i < b.len() {
        match (escaped, b[i]) {
            (true, _) => escaped = false,
            (false, b'\\') => escaped = true,
            (false, b'"') => return Some(i + 1),
            _ => {}
        }
        i += 1
    }
    None
}
/// Where the value that begins at `i` ends.
fn any_end(b: &[u8], i: usize) -> Option<usize> {
    match b.get(i)? {
        b'{' | b'[' => value_end(b, i),
        b'"' => string_end(b, i),
        _ => Some(i + b[i..].iter().position(|c| matches!(c, b',' | b'}' | b']') || c.is_ascii_whitespace()).unwrap_or(b.len() - i)),
    }
}
/// The members of the object that begins at `i`: each key as it is written, and where its value is.
fn members(t: &str, i: usize) -> Option<Vec<(&str, Range<usize>)>> {
    let b = t.as_bytes();
    (b.get(i) == Some(&b'{')).then_some(())?;
    let mut i = ws(b, i + 1);
    let mut out = vec![];
    loop {
        match *b.get(i)? {
            b'}' => return Some(out),
            b',' => {
                i = ws(b, i + 1);
                continue;
            }
            b'"' => {}
            _ => return None,
        }
        let k = string_end(b, i)?;
        let key = &t[i + 1..k - 1];
        i = ws(b, k);
        (b.get(i) == Some(&b':')).then_some(())?;
        let v = ws(b, i + 1);
        let e = any_end(b, v)?;
        out.push((key, v..e));
        i = ws(b, e)
    }
}
/// Where the values of the list that begins at `i` are.
fn items(t: &str, i: usize) -> Option<Vec<Range<usize>>> {
    let b = t.as_bytes();
    (b.get(i) == Some(&b'[')).then_some(())?;
    let mut i = ws(b, i + 1);
    let mut out = vec![];
    loop {
        match *b.get(i)? {
            b']' => return Some(out),
            b',' => {
                i = ws(b, i + 1);
                continue;
            }
            _ => {}
        }
        let e = any_end(b, i)?;
        out.push(i..e);
        i = ws(b, e)
    }
}
