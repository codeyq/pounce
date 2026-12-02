//! Samples of a recording that were made anew (effect `sample_repair`, `audio_process op=repair_samples`). They are of the recording that a clip plays, counted
//! in it: whatever is done to the clip, those samples and no others are other ones. Another recording in the place of the clip has none of them.
use crate::model::*;
use pn_base::*;

pub const KIND: &str = "sample_repair";
/// Parameter of it that holds them.
pub const EDITS: &str = "edits";
/// Rate that places are counted at.
pub const RATE: i64 = 48000;
/// Samples of one edit, and of all of them.
pub const LONGEST: usize = 4800;
pub const MOST: usize = 480_000;
/// Channels of a recording that can be told apart.
pub const CHANNELS: u8 = 64;

/// Values from `start` on, of one channel of the recording (from 1) or of all of them (0).
#[derive(Clone, Debug, PartialEq)]
pub struct SampleEdit {
    pub start: i64,
    pub channel: u8,
    pub values: Vec<f32>,
}
impl SampleEdit {
    pub fn end(&self) -> i64 {
        self.start + self.values.len() as i64
    }
}
/// What a clip plays.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Recording {
    /// Medium and stream; what its file holds (`MediaInfo::fingerprint`, 0: not known).
    Media { media: Id, stream: u32, holds: u64 },
    /// The timeline inside; of a multicam clip its angle, and which of what it recorded (`Clip::stream`).
    Inside { timeline: Id, angle: Option<(u32, u32)> },
    /// A tone.
    Tone,
}
impl Recording {
    pub fn of(p: &Project, c: &Clip) -> Option<Recording> {
        Some(match c.kind {
            ClipKind::Media => Recording::Media { media: c.media, stream: c.stream, holds: p.media_item(c.media)?.info.fingerprint },
            ClipKind::Compound => Recording::Inside { timeline: c.sequence, angle: None },
            ClipKind::Multicam => Recording::Inside { timeline: c.sequence, angle: Some((c.angle, c.stream)) },
            ClipKind::Generator => Recording::Tone,
            _ => return None,
        })
    }
    /// The same one. (An item whose file was linked anew is the recording that it was; another item of the same file is it too.)
    pub fn is(&self, o: &Recording) -> bool {
        match (self, o) {
            (Recording::Media { media: a, stream: s, holds: x }, Recording::Media { media: b, stream: t, holds: y }) => s == t && (*a != 0 && a == b || *x != 0 && x == y),
            _ => self == o,
        }
    }
    fn text(&self) -> String {
        match self {
            Recording::Media { media, stream, holds } => format!("media:{media}:{stream}:{holds:x}"),
            Recording::Inside { timeline, angle: None } => format!("timeline:{timeline}"),
            Recording::Inside { timeline, angle: Some((a, s)) } => format!("timeline:{timeline}:{a}:{s}"),
            Recording::Tone => "tone".into(),
        }
    }
    fn read(s: &str) -> Option<Recording> {
        let v: Vec<&str> = s.split(':').collect();
        Some(match v[..] {
            ["media", m, s, h] => Recording::Media { media: m.parse().ok()?, stream: s.parse().ok()?, holds: u64::from_str_radix(h, 16).ok()? },
            ["timeline", t] => Recording::Inside { timeline: t.parse().ok()?, angle: None },
            ["timeline", t, a, s] => Recording::Inside { timeline: t.parse().ok()?, angle: Some((a.parse().ok()?, s.parse().ok()?)) },
            ["tone"] => Recording::Tone,
            _ => return None,
        })
    }
}

/// The text of the parameter: the recording, then its samples. Without a recording (of earlier builds) they are counted in the time of the clip, on its two
/// sides, and lie on what was heard.
pub fn to_text(of: Option<&Recording>, v: &[SampleEdit]) -> String {
    let mut b = vec![];
    for e in v {
        b.extend(e.start.to_le_bytes());
        b.push(e.channel);
        b.extend((e.values.len() as u16).to_le_bytes());
        e.values.iter().for_each(|x| b.extend(x.to_le_bytes()));
    }
    format!("{}{}", of.map_or(String::new(), |r| r.text() + ";"), base64_encode(&b))
}
/// The recording of a text, without reading the rest.
pub fn recording(s: &str) -> Option<Recording> {
    Recording::read(s.split_once(';')?.0.trim())
}
/// What cannot be read ends the list.
pub fn from_text(s: &str) -> Vec<SampleEdit> {
    let b = base64_decode(s.split_once(';').map_or(s, |x| x.1).trim()).unwrap_or_default();
    let (mut v, mut at, mut all) = (vec![], 0, 0);
    while let (Some(h), true) = (b.get(at..at + 11), all < MOST) {
        let start = i64::from_le_bytes(h[..8].try_into().unwrap_or_default());
        let n = u16::from_le_bytes([h[9], h[10]]) as usize;
        let Some(x) = b.get(at + 11..at + 11 + 4 * n).filter(|_| n > 0 && n <= LONGEST && h[8] <= CHANNELS) else { break };
        let values: Vec<f32> = x.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).map(|v| if v.is_finite() { v.clamp(-8.0, 8.0) } else { 0.0 }).collect();
        // (far from every recording: what is added to it stays in range)
        v.push(SampleEdit { start: start.clamp(-(1 << 48), 1 << 48), channel: h[8], values });
        at += 11 + 4 * n;
        all += n;
    }
    v
}
/// The effects of a clip that hold samples of a recording, with it.
fn held(v: &mut [Effect]) -> impl Iterator<Item = (&mut Effect, Recording)> {
    v.iter_mut().filter(|e| e.kind == KIND).filter_map(|e| recording(e.params.text(EDITS)).map(|r| (e, r)))
}
/// Whether a clip has samples of any recording.
pub fn has(v: &[Effect]) -> bool {
    v.iter().any(|e| e.kind == KIND)
}
/// A new edit goes over what was there.
pub fn put(all: &mut Vec<SampleEdit>, new: SampleEdit, channels: u8) {
    let (a, b) = (new.start, new.end());
    let part = |e: &SampleEdit, channel: u8, from: i64, to: i64| (from < to).then(|| SampleEdit { start: from, channel, values: e.values[(from - e.start) as usize..(to - e.start) as usize].to_vec() });
    let mut out = Vec::with_capacity(all.len() + 2);
    for e in all.drain(..) {
        let under = e.start < b && e.end() > a && (new.channel == 0 || e.channel == 0 || e.channel == new.channel);
        if !under {
            out.push(e);
            continue;
        }
        out.extend(part(&e, e.channel, e.start, e.end().min(a)));
        out.extend(part(&e, e.channel, e.start.max(b), e.end()));
        // what was of every channel stays on the others
        if e.channel == 0 && new.channel != 0 {
            out.extend((1..=channels).filter(|c| *c != new.channel).filter_map(|c| part(&e, c, e.start.max(a), e.end().min(b))));
        }
    }
    out.push(new);
    *all = out;
}
/// Media and timelines got other ids; None: it is not here, and what is of it is of nothing that could be meant.
pub fn renamed(v: &mut [Effect], media: &mut dyn FnMut(Id) -> Option<Id>, timeline: &mut dyn FnMut(Id) -> Option<Id>) {
    for (e, r) in held(v) {
        let n = match r {
            Recording::Media { media: m, stream, holds } => Recording::Media { media: media(m).unwrap_or(0), stream, holds },
            Recording::Inside { timeline: t, angle } => Recording::Inside { timeline: timeline(t).unwrap_or(0), angle },
            Recording::Tone => r,
        };
        if n != r {
            let t = e.params.text(EDITS).split_once(';').map_or("", |x| x.1).to_string();
            e.params.set_text(EDITS, &format!("{};{t}", n.text()));
        }
    }
}
/// The clip shows a copy of the timeline that it showed.
pub fn shows_copy(c: &mut Clip, timeline: Id) {
    let was = std::mem::replace(&mut c.sequence, timeline);
    renamed(&mut c.afx, &mut Some, &mut |i| Some(if i == was { timeline } else { i }));
}
/// The medium begins `by` later than it did (its file was cut), and the file is another one.
pub fn begins_later(v: &mut [Effect], of: Id, by: Time) {
    for (e, r) in held(v) {
        let Recording::Media { media, stream, .. } = r else { continue };
        if media != of {
            continue;
        }
        let d = by.to_scale(RATE);
        let mut all = from_text(e.params.text(EDITS));
        all.iter_mut().for_each(|x| x.start -= d);
        all.retain(|x| x.end() > 0);
        e.params.set_text(EDITS, &to_text(Some(&Recording::Media { media, stream, holds: 0 }), &all));
    }
}
/// What was repaired of the timeline inside is repaired of the recording that lies in it as `x`, when that takes the place of `c`.
pub fn taken_out(p: &Project, v: &mut [Effect], c: &Clip, x: &Clip) {
    let Some((inside, to)) = Recording::of(p, c).zip(Recording::of(p, x)) else { return };
    for (e, r) in held(v) {
        if !r.is(&inside) {
            continue;
        }
        let mut out: Vec<SampleEdit> = vec![];
        for s in from_text(e.params.text(EDITS)) {
            if let Some(n) = through(&s, x) {
                put(&mut out, n, 2)
            }
        }
        e.params.set_text(EDITS, &to_text(Some(&to), &out));
    }
}
/// Samples of a timeline as those of a recording that lies in it.
fn through(s: &SampleEdit, x: &Clip) -> Option<SampleEdit> {
    if x.freeze || x.remap.len() > 1 {
        return None;
    }
    // (backwards the instant just before: of the sample that lies in front of it)
    let back = if x.reverse { 1.0 - RATE as f64 / FLICKS as f64 } else { 0.0 };
    let at = |i: i64| x.source_time(Time::from_scale(i, RATE)).0 as f64 * RATE as f64 / FLICKS as f64 - back;
    let last = s.values.len() - 1;
    let (a, b) = (at(s.start), at(s.start + last as i64));
    let (lo, hi) = ((a.min(b) + 0.5).floor() as i64, (a.max(b) + 0.5).floor() as i64);
    let n = ((hi - lo) as usize + 1).min(LONGEST);
    let values = (0..n)
        .map(|k| {
            let f = if n < 2 { 0.0 } else { k as f64 / (n - 1) as f64 * last as f64 };
            let f = if b < a { last as f64 - f } else { f };
            let j = f as usize;
            let d = (f - j as f64) as f32;
            if d == 0.0 { s.values[j] } else { s.values[j] + (s.values[(j + 1).min(last)] - s.values[j]) * d }
        })
        .collect();
    Some(SampleEdit { start: lo, channel: s.channel, values })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn edit(start: i64, channel: u8, values: &[f32]) -> SampleEdit {
        SampleEdit { start, channel, values: values.to_vec() }
    }
    #[test]
    fn edits_travel_as_text() {
        let v = vec![edit(-3, 0, &[0.25, -1.0]), edit(1 << 40, 64, &[0.0; 7])];
        for of in [None, Some(Recording::Media { media: 7, stream: 2, holds: 0xfe }), Some(Recording::Inside { timeline: 5, angle: None }), Some(Recording::Inside { timeline: 5, angle: Some((1, ALL_STREAMS)) }), Some(Recording::Tone)] {
            let t = to_text(of.as_ref(), &v);
            assert_eq!((from_text(&t), recording(&t)), (v.clone(), of));
        }
        assert!(from_text("").is_empty() && from_text("!!").is_empty() && from_text("AAAA").is_empty() && from_text("media:7:0:0;").is_empty());
        assert!(recording("media:x:0:0;AAAA").is_none() && recording("media:7;AAAA").is_none() && recording("AAAA").is_none());
        let mut t = to_text(None, &v);
        t.truncate(t.len() - 8);
        assert_eq!(from_text(&t), v[..1]);
        // a place out of the world is in it
        let far = from_text(&to_text(None, &[edit(i64::MAX, 0, &[1.0]), edit(i64::MIN, 0, &[1.0])]));
        assert!(far.iter().all(|e| e.end().checked_mul(16).is_some()), "{far:?}");
    }
    #[test]
    fn what_is_new_goes_over_what_was_there() {
        let at = |v: &[SampleEdit], i: i64, c: u8| v.iter().filter(|e| (e.channel == 0 || e.channel == c) && e.start <= i && i < e.end()).map(|e| e.values[(i - e.start) as usize]).collect::<Vec<_>>();
        let mut v = vec![];
        put(&mut v, edit(10, 0, &[1.0; 10]), 2);
        put(&mut v, edit(5, 1, &[2.0; 8]), 2);
        put(&mut v, edit(15, 0, &[3.0, 4.0]), 2);
        for i in 0..30 {
            let one = match i {
                5..13 => vec![2.0],
                15 => vec![3.0],
                16 => vec![4.0],
                10..20 => vec![1.0],
                _ => vec![],
            };
            let two = match i {
                15 => vec![3.0],
                16 => vec![4.0],
                10..20 => vec![1.0],
                _ => vec![],
            };
            assert_eq!((at(&v, i, 1), at(&v, i, 2)), (one, two), "{i}: {v:?}");
        }
    }
    #[test]
    fn a_recording_is_the_same_one_where_its_file_or_its_item_is() {
        let m = |media, stream, holds| Recording::Media { media, stream, holds };
        assert!(m(7, 0, 1).is(&m(7, 0, 2)) && m(7, 0, 1).is(&m(8, 0, 1)) && m(7, 0, 0).is(&m(7, 0, 0)));
        assert!(!m(7, 0, 1).is(&m(7, 1, 1)) && !m(7, 0, 0).is(&m(8, 0, 0)) && !m(0, 0, 0).is(&m(0, 0, 0)));
        assert!(!Recording::Tone.is(&m(7, 0, 1)));
        let i = |angle| Recording::Inside { timeline: 5, angle };
        assert!(i(None).is(&i(None)) && !i(Some((0, 0))).is(&i(Some((1, 0)))) && !i(Some((0, 0))).is(&i(Some((0, 1)))));
    }
    #[test]
    fn what_lies_in_a_timeline_is_taken_out_of_it() {
        let s = |x: f64| Time::from_secs(x);
        let x = Clip { start: s(2.0), dur: s(4.0), src_in: s(10.0), ..Default::default() };
        let e = edit(3 * 48000, 0, &[1.0, 2.0, 3.0]);
        assert_eq!(through(&e, &x), Some(edit(11 * 48000, 0, &[1.0, 2.0, 3.0])));
        // backwards the last sample is the first
        let back = through(&e, &Clip { reverse: true, ..x.clone() }).unwrap();
        assert_eq!(back.values, [3.0, 2.0, 1.0]);
        assert_eq!(back.start, 13 * 48000 - 3);
        // half as fast: half as many samples of the recording
        let slow = through(&edit(3 * 48000, 1, &[0.0, 1.0, 2.0, 3.0, 4.0]), &Clip { speed: 0.5, ..x }).unwrap();
        assert_eq!(slow, edit(10 * 48000 + 24000, 1, &[0.0, 2.0, 4.0]));
    }
}
